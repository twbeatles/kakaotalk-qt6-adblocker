# Project Audit — kakaotalk-qt-adblocker

- 감사 일자: 2026-10-28 (UTC)
- 감사 범위: 기능 구현·런타임 안정성 (코드 수정 없음, 리포트만 작성)
- 감사 방식: 문서 정독 + 전 크레이트 소스 직접 열람 + 호출 관계 추적(muse.search 기반) + 전체 테스트 실행 + 실측 바이너리 읽기 전용 E2E 2건
- 주의: CodeGraph MCP는 이 세션에서 사용할 수 없어 사용하지 않았음. 아래 "호출/영향 범위"는 직접 파일 열람과 ripgrep 기반 기호 추적으로 작성했음. 실행하지 않은 테스트를 실행했다고 기술하지 않음.

## 0. Follow-up — 지적사항 수리 완료 (2026-10-28)

아래 4·5·7장의 모든 항목을 수정하고 회귀 테스트를 추가했다. 검증은 `dev_check.ps1` 게이트와 동일(fmt → clippy `-D warnings` → `cargo test --workspace`)으로 수행했다.

- ISSUE-001: `cargo fmt` 적용. fmt 게이트 녹색.
- ISSUE-002: `reflow.rs`에 `detect_unclean_shutdown` + `nudge_stale_helper_to_restore` 추가, watch 시작 시 잔재 정리·재시작 권고. 테스트 3건(`reflow::tests`).
- ISSUE-003: `Engine::last_snapshot_main_missing` + `main_missing()` 추가. 상주 상태·콘솔 로그·단발 `--shadow` JSON(`main_missing`)에 노출. 테스트 1건(`missing_main_window_is_reported_not_silent`).
- ISSUE-004: `relaunch_previous`에 2초 조기 종료 감지(`RELAUNCH_EARLY_EXIT_GRACE`). 테스트 2건.
- ISSUE-005: `RestoreJournal::retire_stale_generations` 추가. 타깃 재식별 시 호출하고 보고는 종료 시 복원 보고에 합산. 테스트 1건.
- 갭: `ensure_running` 대기 중 `--stop` 폴링(`stop_requested`), 앱 폴더 설치 임시본 스위프(`sweep_stale_install_temps`, `prepare_update`에서 호출), `resolve_helper` 출시/개발 분리(출시는 앱 폴더만, 개발 빌드만 소스 트리 폴백), 서브트리 탐색 방문 상한(`MAX_SUBTREE_VISITS`, 초과 시 불완전 보고). 테스트 4건.
- 문서: README의 "Qt DLL 네 개 해시" 문구를 실제 검증(실행 파일명·SHA-256·서명 신뢰 체인·프로파일 판정·빌드 시 해시 핀)에 맞게 정정.
- CLAUDE.md/AGENTS.md는 생성하지 않음. 없는 파일을 전제로 하지 않도록 6장에 기록된 상태로 둔다.

## 1. Executive Summary

### 프로젝트 전체 상태

카카오톡 Qt6 베타(`KakaoTalkUI.exe`) 하단 광고 영역을 정리하는 Windows 전용 Rust 네이티브 도구다.
5개 크레이트(`qt6-core` 순수 판정 / `qt6-win32` Win32 어댑터 / `qt6-engine` 상태 기계·저널·검증 /
`qt6-app` CLI 진입점 / `qt6-updater` 셀프 업데이트 헬퍼)로 책임이 분리되어 있고,
관찰→판정→안전 게이트→적용→복원의 fail-closed 설계가 코드 전반에 일관되게 적용되어 있다.
`cargo test --workspace` 16개 스위트 77개 테스트가 전부 통과했고,
실행 중인 실제 카카오톡 프로세스(pid 5708) 대상으로 읽기 전용 E2E(`--shadow`, `--inspect`)를 실행해
탐지 파이프라인과 빌드 검증(해시·서명)이 실제로 동작함을 확인했다.

### 전체 위험도

**Acceptable에 가까운 Needs Work.** 핵심 안전 설계(게이트·저널·복원·서명 업데이트)는 견고하다.
다만 CI 품질 게이트를 깨는 `fmt` 위반이 현재 트리에 존재하고(Confirmed),
주입형 레이아웃 정리(Reflow)의 강제 종료 경로와 조용한 탐지 성능 저하 지점이 남아 있다.

### 가장 중요한 문제 3~5개

1. [ISSUE-001] CI 게이트 실패: `cargo fmt --check` 위반 2건 — Confirmed / Medium
2. [ISSUE-002] 강제 종료 시 Reflow(프로세스 내부 변경) 복원 공백 — Likely / Medium
3. [ISSUE-003] 메인 창 식별의 정확 일치 의존 — 변경 시 핵심 기능이 조용히 불능 — Likely / Medium
4. [ISSUE-004] 롤백 재실행 무검증(`relaunch_previous`) — Likely / Low
5. [ISSUE-005] 재시작 누적 저널 미정리로 watch 장기 실행 시 라운드당 Win32 호출 증가 — Likely / Low

### 데이터 손상/유실 가능성 여부

사용자 데이터(채팅·설정)를 직접 다루지 않으므로 사용자 데이터 유실 가능성은 사실상 없다.
다만 업데이트 교체 실패 시 실행 파일 자체가 일시적으로 없는 상태가 될 수 있으나,
백업(`*.exe.old`) + 중단 복구(`recover_interrupted_swap`) + 롤백 경로가 코드·테스트로 갖춰져 있다.
저널·설정 파일은 원자적 저장 + 손상 시 자가 치유(`.corrupt-*.bak`)가 확인됐다.

### 가장 먼저 수정해야 할 영역

`crates/qt6-app/src/commands/watch/` 2개 파일의 `cargo fmt` 위반 (CI가 현재 적색이므로).

## 2. Project Understanding

### 프로젝트 목적

새 카카오톡 PC 베타(Qt6, `KakaoTalkUI.exe`, 검증 빌드 26.9.2.447) 하단 광고 공간을 제거하고
채팅 목록을 확장한다. 기본값은 레이아웃 확장 + 트레이 상주이며,
`--no-reflow`(외부 Win32 숨김만), `--shadow`(변경 없는 관찰) 대체 경로가 있다.
관리자 권한 불필요(asInvoker), 설치된 카카오톡·hosts·DNS·네트워크는 변경하지 않는다.

### 주요 entrypoint

- `crates/qt6-app/src/main.rs` — 얇은 컴포지션 루트. 파싱(`cli/`) → 프로파일 로딩(`runtime/profile.rs`) → 분기(`commands/`).
  종료 코드 규약: 0 정상 / 2 지원 외 OS / 3 미검증 빌드 / 4 관찰 오류 / 5 복원 실패 / 6 권한·타깃 검증 실패.
- `crates/qt6-updater/src/main.rs` — 셀프 업데이트 헬퍼. `--protocol-version` / `--recover` / 교체 실행.
- `scripts/build_reflow_helper.ps1` — 내장 Qt 실행기(PyInstaller+Frida) 빌드. `build.rs`가 산출물을 EXE에 포함.

### 핵심 모듈

| 모듈 | 책임 |
| :--- | :--- |
| `qt6-core` | 순수 판정. `evaluate`/`signals`/`profile`/`graph`/`model`. I/O 없음 |
| `qt6-win32` | Win32 어댑터. `RealWin32`(읽기+`SW_HIDE`/`SW_SHOWNA`만) / `FakeWin32`(테스트) / `hook`(WinEventHook) / `tray` / `process` / `startup` / `signature` / `single_instance` / `snapshot` / `desktop` |
| `qt6-engine` | `Engine`(관찰→게이트→적용→복원) / `gate`(MutationsSafetyGate) / `journal`(복원 저널) / `verifier`(해시·서명·시작시각) |
| `qt6-app` | `cli`+`runtime`+`commands`(watch 세션/라운드 포함) / `update`(서명 매니페스트·다운로드·스테이징) / `settings`·`log`·`config`·`reflow` |
| `qt6-updater` | 원자적 교체 트랜잭션(`transaction`) + 준비 handshake + 롤백 |

### 데이터 저장 방식

파일 기반만 사용(DB 없음). `%APPDATA%/KakaoTalkQt6AdBlocker/` 아래
`restore_journal.json`(숨긴 창 소유권 + respawn 이력),
`qt6_settings.json`(상주 설정), `qt6_adblock.log`(1MB 회전×3세대),
`reflow-runtime/`(헬퍼 제어·상태). 업데이트 락·스테이징은 `%TEMP%`에 고유명+원자 생성.
모두 원자적 저장(고유 임시파일 + rename) + 손상 시 `.corrupt-<ts>.bak` 격리 후 기본값 복구.

### 외부 의존성

- 카카오톡 베타 프로세스(관찰·검증 대상, 수정 대상 아님. Reflow 모드에서는 내부 Qt 속성 변경용 헬퍼가 대상 프로세스에 로드됨)
- GitHub Releases(업데이트 매니페스트·아티팩트, ed25519 서명 + URL 핀 + 해시·크기 검증)
- Windows OS API(Win32, WinVerifyTrust, 레지스트리 HKCU Run, 트레이)
- 빌드 시에만: Python/PyInstaller/Frida(내장 실행기 제작용)

### 핵심 실행 흐름

`main(CLI 파싱·기본모드 정규화) → load_profile(빌드 고정 프로파일) → discover_target_pid → verify_current_build(해시+서명+이름) → Engine::shadow/apply(스냅샷→프로파일 판정→게이트→SW_HIDE+저널) → 종료 시 restore(소유분만 SW_SHOWNA) → 결과/종료코드`

업데이트 흐름:
`--update → check_for_update(서명 매니페스트) → prepare_update(헬퍼 검증·다운로드·해시) → launch_helper 후 자살 → 헬퍼: 부모 종료 대기 → 원자 교체 → 준비 handshake(60s·250ms 생존) → 실패 시 롤백`

## 3. Audit Coverage & Limitations

### 실제 확인한 주요 모듈

전 크레이트 소스를 직접 열람했다. 특히 정독한 파일:
`commands/watch/{mod,session,round}.rs`, `commands/{apply,restore,shadow,update_cmd,startup}.rs`,
`runtime/{target,suspend,instance,console,redact,profile}.rs`, `cli/{args,modes}.rs`,
`engine/{state,gate,journal,verifier}.rs`, `win32/{api,real,snapshot,process,hook,tray,startup,signature,single_instance,desktop,fake}.rs`,
`core/{evaluate,profile,signals,model,graph}.rs`,
`update/{staging,manifest,http,model,version,canonical,error}.rs`,
`updater/{lib,transaction,main}.rs`, `settings.rs`, `log.rs`, `reflow.rs`,
양 `build.rs`, `ci.yml`, `dev_check.ps1`, `profiles/beta-26.9.2.447.json`, 루트 `update.json`.

### CodeGraph 대신 수행한 호출 관계 분석

CodeGraph MCP를 사용하지 못했으므로 `muse.search`(ripgrep)로 다음 관계를 추적했다:
`run_watch` → `WatchSession::begin` → `guard_single_instance`/`ConfigMutex`/`spawn_hook_thread`/`TrayHandle::install`,
라운드 → `pump_tray`/`wait_for_event`/`refresh_target_on_restart`/`check_drift`/`plan_round`/`run_reflow_step`/`run_legacy_apply_step`/`run_shadow_step`,
`apply` → `collect_snapshot` → `evaluate_with_profile` → `decide` → `hide_window` → `record_hide`,
`restore` → `prune_dead_entries` → `restore_all` → `show_window_noactivate`,
업데이트 → `prepare_update` → `launch_helper` → `update_executable_with` → `PreparedInstall::commit`/`launch_verified`.
`PidWatch`·`run_message_pump`·`canonical_payload`(비-python版) 등 공개 API 중 앱 경로에서 호출되지 않는 표면도 확인했다.

### 실행한 테스트

- `cargo test --workspace`: 16 스위트 77 테스트 전부 통과(0 실패). 일시적 단일 실패(`qt6-updater` 1건)가 한 차례 관측됐으나
  단독·전체 재실행에서 모두 통과하는 flaky였고, 해당 크레이트는 이번 세션 변경 범위 밖이다.
- `cargo fmt --all -- --check`: 위반 2건(아래 ISSUE-001).
- `cargo clippy -p qt6-app --all-targets`: 신규 경고 없음.
- 실측 E2E(읽기 전용, 프로덕션 데이터 변경 없음):
  `--shadow --json --rounds 1` → `target_pid 5708, 12 창, confirmed_ads 1(hwnd 199652), mutations 0` 정상;
  `--inspect --json` → `hash_match true, signature_valid true, verified true` 정상.
- `--self-check` 실행 → 프로파일·버전·트레이 번들 상태 정상 출력.

### 확인하지 못한 환경/외부 서비스

- 실제 광고 은닉·복원·Reflow 적용(변경 동작이므로 실행하지 않음. Fake 기반 `safety.rs`로만 확인).
- 셀프 업데이트 전체 사이클(서버 매니페스트·교체·롤백 실기동).
- 카카오톡 미실행·재시작·버전 변경·다중 실행 등 장시간 상주 시나리오.
- 비-Windows 빌드/실행, Windows 10 vs 11 차이, 백신 간섭, 샌드박스 세션.
- 내장 Reflow 헬퍼(Frida) 내부 동작 — Rust 측 제어 (`ReflowRuntime`)와 빌드 스크립트·문서로만 확인.
- GitHub Releases 채널의 실제 `update.json` 내용(루트 사본만 확인).

### 분석상의 한계

정적 열람 + 단위/통합 테스트 + 읽기 전용 실측에 근거한다. Reflow 주입 경로와 장시간 watch 루프의 타이밍·리소스 거동은
코드 추론 수준이며, 해당 항목은 신뢰도를 `Likely` 이하로 표기했다.

## 4. High-Risk Issues

### [ISSUE-001] CI 품질 게이트를 깨는 `cargo fmt` 위반 2건

- **위치:** `crates/qt6-app/src/commands/watch/mod.rs:73`(`prune_dead_entries` 호출부),
  `crates/qt6-app/src/commands/watch/round.rs:212`(`shadow` 호출부)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** `cargo fmt --all -- --check`가 diff 2건을 보고한다. CI(`.github/workflows/ci.yml`)와
  `scripts/dev_check.ps1`의 첫 게이트가 fmt이므로 현재 트리 상태로는 CI가 적색이다.
- **발생 조건:** 항상. 포맷 검사만으로 재현된다.
- **영향:** 병합 차단, 품질 게이트 신뢰 저하. 런타임 영향은 없다.
- **근거:** 직접 실행한 fmt 출력에서 위 두 위치의 줄바꿈 diff를 확인함.
- **반증 확인:** clippy는 깨끗했고 테스트도 전부 통과하므로 기능 회귀는 아니다.
  그러나 fmt 게이트는 자동 검사라 어떤 wrapper도 구제하지 못한다.
- **호출/영향 범위:** watch teardown·섀도우 단계 내부 표현식. 호출자는 없고 CI 파이프라인만 영향.
- **권장 수정 방향:** `cargo fmt` 실행 후 diff가 위 2건만인지 확인하고 커밋.
- **필요한 회귀 테스트:** CI 자체가 테스트이므로 별도 테스트 불필요. 로컬 `dev_check.ps1` 통과 확인.

### [ISSUE-002] 강제 종료 시 Reflow 내부 변경의 복원 공백

- **위치:** `crates/qt6-app/src/reflow.rs`(`ReflowRuntime::stop`/`Drop`), `crates/qt6-app/src/commands/watch/mod.rs`(`teardown`)
- **우선순위:** Medium
- **신뢰도:** Likely
- **문제:** 정상 종료 경로는 `teardown → reflow.stop()`(15초 대기·`RESTORED` 확인)과
  자식의 `--parent-pid` 감시로 복원한다. 그러나 작업 관리자 강제 종료·전원 차단 등 비정상 종료에서는
  앱·헬퍼 양쪽이 함께 죽을 수 있고, 이때 Qt 내부 변경은 카카오톡 프로세스 안에 남아
  카카오톡 재시작 전까지 유지된다. README도 "강제 종료와 정상 복원은 구분됩니다"라며 재시작 복구를 안내한다.
- **발생 조건:** watch(Reflow 적용 중) 실행 상태에서 프로세스 강제 종료 + 헬퍼도 함께 종료.
- **영향:** 광고 영역 제거 상태가 카카오톡 재시작 전까지 남는다. 외부 창 숨김(`--no-reflow`)이 아닌
  내부 레이아웃 변경이므로 `--restore-and-exit`으로도 되돌릴 수 없다(헬퍼 없이 내부 상태에 접근 불가).
- **근거:** `stop()`은 `Drop`·명시 호출에만 의존하고, OS kill 시 실행되지 않는다.
  저널 복원 경로(`restore_all`)는 Win32 `SW_SHOWNA`만 다루고 내부 Qt 상태를 모른다.
- **반증 확인:** 헬퍼의 부모 감시·자발 복원, 저널의 소유분 복원, 15초 복원 대기를 확인했다.
  그러나 셋 다 "둘 중 하나라도 살아있음"을 전제하므로 동시 사망을 막지 못한다.
- **호출/영향 범위:** `run_watch` → `WatchSession{reflow}` → `ReflowRuntime` → 외부 `qt6-reflow.exe` 자식.
  영향은 실행 중 카카오톡 창의 내부 레이아웃에만 국한되고, 카카오톡 재시작으로 해소된다.
- **권장 수정 방향:** 시작 시 "이전 세션 비정상 종료 흔적"(`runtime.log`·`qt-reflow-state.json`의 세션 불일치)을 감지해
  사용자에게 카카오톡 재시작 권고를 알리거나, 헬퍼 상태를 먼저 정리하는 시작 시 복구 단계 추가.
- **필요한 회귀 테스트:** Integration — `APPLIED_EXPERIMENT` 상태의 `control_dir`를 둔 채 새 `ReflowRuntime`을 시작했을 때
  경고/정리가 발생하는지. E2E — 헬퍼 kill 후 재시작 시나리오(테스트 환경에서 모의 헬퍼로).

### [ISSUE-003] 메인 창 식별의 정확 일치 의존 — 조건 변경 시 핵심 기능이 조용히 불능

- **위치:** `crates/qt6-core/src/evaluate.rs`(`find_main_window`, `evaluate_window`, `evaluate_with_profile`),
  `profiles/beta-26.9.2.447.json`(`owner_title: "카카오톡"`)
- **우선순위:** Medium
- **신뢰도:** Likely
- **문제:** 메인 창 판정이 `title == "카카오톡"` 정확 일치에 의존한다. 메인 창을 찾지 못하면
  기하학·소유자 신호가 전부 실패해 판정이 `ObserveOnly`/`Ignore`로 떨어지고, 게이트가 변경을 거부한다.
  안전(fail-closed) 측면에서는 올바르지만, 사용자에게는 "감시 중" 표시와 함께 핵심 기능이 조용히 멈춘 것처럼 보인다.
  별도의 "메인 창 미식별" 경고·상태 구분이 없다.
- **발생 조건:** 카카오톡 업데이트로 메인 창 제목이 바뀌거나(미확인 카운트 접미사 등), 로컬라이즈·A/B로 타이틀이 달라질 때.
- **영향:** 광고 차단 불능(변경 0건 지속). 오탐이 아니라 미탐 방향이므로 오적용 위험은 없다.
- **근거:** 세 판정 진입점 모두 동일 조건을 공유하고, `matches_bottom_geometry`·`owner_ok`가 `main: None`이면
  무조건 실패하는 것을 코드로 확인. `run_shadow_step`의 상태 문구는 광고 건수만 표시한다.
- **반증 확인:** 프로파일 `owner_title` 일치 검사도 같은 문자열을 쓰므로 이중 보호가 아니라 단일 장애점이다.
  불완전 관찰 플래그(`incomplete`)는 AdFit 증거 부재만 반영하고 메인 미식별을 별도 보고하지 않는다.
- **호출/영향 범위:** `collect_snapshot` → `find_main_window` → `shadow`/`apply` 전 라운드. 영향 모듈은 판정·게이트·상태 표시.
- **권장 수정 방향:** 메인 미식별을 별도 상태(`MAIN_NOT_FOUND`)로 보고하고 트레이·섀도우 출력에 노출.
  장기적으로 클래스·기하학 기반 후보 선정을 제목 검사의 보조로 추가.
- **필요한 회귀 테스트:** Unit — 제목이 `카카오톡 (3)`인 메인 창 스냅샷에서 `find_main_window`가 `None`임을 고정하는 테스트
  (현재 동작 명세화) + 상태 보고에 미식별 사유가 포함되는지 검증하는 명령 수준 테스트.

### [ISSUE-004] 롤백 재실행 무검증 — 깨진 롤백이 성공으로 보고될 수 있음

- **위치:** `crates/qt6-updater/src/lib.rs`(`relaunch_previous`), `crates/qt6-updater/src/main.rs`(recover/실패 경로)
- **우선순위:** Low
- **신뢰도:** Likely
- **문제:** `relaunch_previous`는 `Command::spawn` 성공만을 보고한다. 롤백된 이전 버전이 기동 직후 즉시 죽어도
  성공(`true`)으로 처리되어 헬퍼가 종료 코드 0으로 끝날 수 있다. 정방향 교체에는 준비 handshake+250ms 생존 확인
  (`launch_verified`)이 있지만 롤백 경로에는 없다.
- **발생 조건:** 업데이트 실패 + 백업본도 실행 불가(드물게, 예: 백업 손상·공유 위반) 상태에서 `--recover` 또는 자동 롤백 재실행.
- **영향:** 사용자에게 "복원했지만 실행하지 못했습니다" 대신 조용한 종료. 실행 파일 자체는 보존되므로
  사용자가 직접 더블클릭하면 복구 가능. 데이터 영향 없음.
- **근거:** `relaunch_previous` 본문에 생사 확인이 없고, 호출 측도 반환값 참/거짓만으로 종료 코드를 정한다.
- **반증 확인:** 백업 무결성 검사(`restore_previous_version`의 빈 백업 거부), `should_relaunch_previous`의
  대기초과 분기는 확인했다. 그러나 "spawn 성공 = 실행 성공" 간극은 남아 있다.
- **호출/영향 범위:** updater main의 두 재실행 지점. 영향은 업데이트 실패 후 복구 UX로 한정.
- **권장 수정 방향:** 롤백 재실행에도 경량 생존 확인(예: 수초 내 조기 종료 감지, handshake 없이)을 적용하거나,
  spawn-only임을 오류 대화상자 문구에 명시.
- **필요한 회귀 테스트:** Integration — 즉시 종료하는 가짜 이전 버전을 `relaunch_previous` 계열로 실행해
  실패로 보고되는지 검증(현재는 성공 보고됨을 고정하는 회귀 테스트부터).

### [ISSUE-005] 재시작 누적 저널 미정리로 장기 상주 시 라운드당 Win32 호출 증가

- **위치:** `crates/qt6-engine/src/state.rs`(`detect_respawns`), `crates/qt6-engine/src/journal.rs`(`pending`),
  `crates/qt6-app/src/commands/watch/{mod,round}.rs`(호출부)
- **우선순위:** Low
- **신뢰도:** Likely
- **문제:** `detect_respawns`는 저널의 미복원 항목 전체를 매 라운드 순회하며 `window_detail`을 호출한다.
  타깃 재시작으로 생긴 구세대 항목은 pid/start 불일치로 건너뛰지만 목록에서는 제거되지 않고,
  watch 루프 안에서는 `prune_dead_entries`가 호출되지 않으므로(teardown·복원 명령에서만 호출)
  카카오톡 재시작이 반복되면 순회량이 누적된다.
- **발생 조건:** `--watch --no-reflow` 장기 상주 + 카카오톡 재시작 반복 + 숨김 기록 존재.
- **영향:** 라운드당 수십~수백 건의 여분 Win32 조회. 정확성 영향은 없다(불일치 항목은 건너뜀).
- **근거:** `refresh_target_on_restart`에 저널 정리 호출이 없고, `pending()`은 `restored == false` 전체를 반환함을 확인.
- **반증 확인:** 불일치 건너뛰기, 64건 respawn 상한, 스냅샷 상한(`MAX_TOP_WINDOWS` 등)은 확인했다.
  그러나 이들은 항목 수 자체의 증가를 막지 못한다.
- **호출/영향 범위:** watch 매 틱 → `run_legacy_apply_step` → `detect_respawns` → `pending` + `window_detail`.
  기본 Reflow 경로에서는 `engine.apply`를 호출하지 않아 영향이 적다.
- **권장 수정 방향:** 타깃 재식별 시점에 현 세대와 무관한 미복원 항목을 `AlreadyGone`으로 정리하거나,
  `detect_respawns`가 현 세대 항목만 조회하도록 필터.
- **필요한 회귀 테스트:** Unit — 구세대 항목 100건을 넣은 저널에서 `detect_respawns` 호출 후
  Win32 조회 횟수(`window_detail` 호출 수)가 현 세대 항목 수에 비례하는지 검증하는 Fake 카운터 테스트.

## 5. Potential Functional Gaps

- **Likely Gap — Reflow 적용 중 `--stop` 반응 지연.** 중지 파일은 루프 틱마다 확인되지만
  `ensure_running`의 30초 초기화 대기·15초 복원 대기 중에는 확인되지 않는다. 적용 시작 직후 중지 요청 시
  최대 수십 초 지연될 수 있다. (추정 아님. 코드 경로 확인.)
- **Likely Gap — 서브트리 토큰 탐색의 시간 상한 부재.** `subtree_title_match`는 레벨당 256개·깊이 4로 유계이나
  비정상적으로 넓은 창 트리에서 라운드당 탐색량이 급증할 수 있다. 실측 트리(12개 톱レベル)에서는 즉시 끝나고,
  상수 상한·불완전 폴백이 있어 안전 방향이다. perf 추정으로만 기록한다.
- **Likely Gap — 개발용 헬퍼 탐색 폴백.** `resolve_helper`가 앱 폴더에 헬퍼가 없으면
  `target/release|debug` 등 개발 산출물을 조용히 사용한다. 출시 패키지에서는 무해하지만,
  패키징 누락을 개발 단계에서 가릴 수 있다. 출시 빌드에서는 "없으면 오류"가 더 안전하다.
- **추정 — 앱 폴더 잔여 설치 임시파일 무정리.** `PendingFile` 임시본(`.qt6adb-install-*.tmp`)은
  앱 폴더에 생기고 실패 시 Drop으로 지워지지만, 프로세스 kill 시 잔재가 남을 수 있다.
  `sweep_stale_staging`은 `%TEMP%`만 치우므로 앱 폴더 잔재는 쌓일 수 있다.
- **추정 — 장시간 상주 관측성.** watch 라운드 로그는 콘솔 `println` 중심이고 파일 로그는 굵은 이벤트만 남는다.
  장기 드리프트·중단(`suspended`) 원인 추적용 라운드 요약의 파일 기록이 있으면 진단이 쉬워진다.
- **추정 — OS 하한·환경 사전 검사 부재.** Windows 10/11을 전제하지만 버전 하한 체크가 없고,
  익스플로러 미가동(트레이 불가) 시 헤드리스 폴백은 있으나 사용자에게 별도 안내가 없다.

## 6. Documentation Mismatches

- **CLAUDE.md / AGENTS.md 없음.** 감사 지시에서 전제한 두 파일이 리포지토리에 존재하지 않는다(루트·하위 전체 검색).
  개발 규칙의 정식 출처는 `README.md`의 빌드 가이드, `docs/` 문서군, `ci.yml`이다. 없는 파일을 전제로 한 협업에 주의.
- **"Qt DLL 네 개의 해시" 주장과 구현의 불일치(Likely).** README 핵심 동작은
  "EXE와 Qt DLL 네 개의 해시"를 확인한다고 기술한다. 그러나 Rust 코드 전체와 헬퍼 빌드 스크립트에서
  DLL 해시 검증을 찾지 못했다. 확인된 검증은 실행 파일명·SHA-256·Authenticode 신뢰 체인·프로세스 시작시각이며,
  빌드 시점에는 QML 리소스·타깃 EXE 해시 핀(`prepare_qml_reflow.py`)이 있다.
  Reflow 헬퍼 내부에서 DLL 검사를 할 가능성은 배제하지 못하므로(헬퍼 내부는 미확인) `Likely`로 표기한다.
- **그 외 README와 구현의 주요 흐름(기본 상주·트레이 메뉴·`--stop`·복원·업데이트·종료 코드)은 일치한다.**
  FAQ Q2의 "Loader가 바뀌면 변경 중단"은 헬퍼 내부 동작으로 Rust 측에서 검증하지 못했다.
- **루트 `update.json`(v0.1.1)은 현재 버전과 동일**하므로 `--check-update`는 `NoUpdate`가 정상이다.
  만료 시각(2027-10-28) 파싱·검증 로직은 단위 테스트로 확인했다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

- ISSUE-001: `cargo fmt` 적용 후 `dev_check.ps1`(fmt→clippy→test) 전체 통과 확인. 코드 수정이 아니라 서식 정렬이므로 위험 없음.
- ISSUE-002: 비정상 종료 흔적 감지 + 시작 시 복구 안내(문구·상태 표시 수준부터).

### Phase 2 — Stability

- ISSUE-003: 메인 미식별 상태 노출(`MAIN_NOT_FOUND` 보고) + 회귀 테스트.
- ISSUE-004: 롤백 재실행 생존 확인 또는 문구 명시 + 회귀 테스트.
- ISSUE-005: 타깃 재식별 시 구세대 저널 정리 + Fake 카운터 테스트.
- 추정 갭: `--stop` 반응성(대기 중에도 중지 파일 폴링), 앱 폴더 임시파일 스위프, 상주 라운드 파일 로그 요약.

### Phase 3 — Structural

- `resolve_helper`의 출시/개발 경로 분리(출시에서는 앱 폴더만 허용).
- 서브트리 탐색 시간 상한 또는 탐색 결과 캐시(불완전 폴백과 함께).
- README의 DLL 검증 문구 정정 또는 헬퍼 측 검증 근거 문서화.
- CLAUDE.md/AGENTS.md 부재 정리(필요 시 작성, 불필요 시 감사 전제에서 제외).

실제 코드는 수정하지 않았다.

## 8. Test Recommendations

- **Unit — 메인 미식별 명세화(ISSUE-003).** 입력: 제목이 `카카오톡 (3)`인 메인 후보 + 일반 배너의 스냅샷.
  기대: `find_main_window`는 `None`, 해당 배너 판정은 강한 판정이 아님. 상태 보고에 미식별 사유 포함.
- **Unit — 구세대 저널 순회 상한(ISSUE-005).** 입력: 구세대 미복원 100건 + 현 세대 1건의 저널에서 `detect_respawns`.
  기대: `window_detail` 호출이 현 세대 항목에만 발생(Fake 카운터).
- **Integration — fmt 게이트(ISSUE-001).** 입력: 현재 트리. 기대: `cargo fmt --all -- --check` 종료 코드 0.
  이미 CI에 있으므로 로컬 재현용으로 `dev_check.ps1` 통과를 고정.
- **Integration — 비정상 종료 흔적 복구(ISSUE-002).** 입력: `APPLIED_EXPERIMENT` 상태의 `control_dir` + 모의 헬퍼.
  기대: 다음 시작 시 경고/정리 경로 진입.
- **Integration — 롤백 보고 정확성(ISSUE-004).** 입력: 즉시 종료하는 가짜 이전 버전.
  기대: 실패 보고(현재 동작은 성공 보고이므로 먼저 현재 동작 고정 테스트 작성 후 수정).
- **Concurrency — 저널·설정 동시 저장.** 입력: 두 프로세스(또는 스레드 8×25회)가 동일 저널·설정에 저장.
  기대: 항상 파싱 가능한 파일(설정은 기존 테스트 존재, 저널은 대응 테스트 추가).
- **Regression — 오라클 계약.** `tests/oracle/contract_cases.json` + `oracle_contract.rs`를 프로파일 변경 시마다 실행.
  기대: 강한 판정 조건 변경이 계약 위반으로 검출됨.
- **Platform-specific — 서명 검증.** `signature.rs` 기존 테스트(시스템 바이너리 유효·무서명 거부)를 유지하고,
  만료·해지 인증서 케이스는 환경 의존이므로 CI 한정으로 표시.
- **E2E(읽기 전용, 수행됨) — `--shadow`/`--inspect`.** 입력: 실행 중인 카카오톡.
  기대: `mutations 0`, `confirmed_ads ≥ 0`, `verified` 불리언. 이번 감사에서 실제 관측값으로 확인済み.

## 9. Final Assessment

- **Functional Correctness: Acceptable.** 탐지·게이트·복원 파이프라인이 실측 E2E로 동작 확인됨.
  단 DLL 검증 문구·메인 식별 강건성은 손봐야 한다.
- **Runtime Stability: Acceptable.** 비정상 종료(Reflow)·장시간 상주 누적 등 조건부 약점이 있으나 정상 경로는 견고.
- **Data Integrity: Good.** 원자 저장·자가 치유·백업·롤백이 코드와 테스트 양쪽으로 확인됨. 사용자 데이터 미취급.
- **Error Resilience: Good.** fail-closed 일관, 명시적 종료 코드, 서명·해시·핸들 재사용 펜스, 재시도 정책(200/500ms, 일시 오류만).
- **Cross-platform Robustness: Acceptable.** Windows 전용을 명시하고 비-Windows 경로를 종료 코드 2로 차단.
  미확인 환경(백신·샌드박스·Win 버전 하한)은 제외.
- **Test Confidence: Acceptable.** 77/77 통과 + Fake 기반 안전 테스트가 탄탄하나, 장시간·충돌·복구 시나리오의
  통합 테스트와 flaky 1건(qt6-updater, 재실행 통과)의 원인 규명이 남았다.

**먼저 수정할 문제 3개:** ISSUE-001(fmt 게이트 적색) → ISSUE-002(비정상 종료 복구 안내) → ISSUE-003(메인 미식별 보고).
