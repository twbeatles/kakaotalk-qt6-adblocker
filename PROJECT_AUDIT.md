# Project Audit

- 감사 일자: 2026-11-02
- 대상: `main` @ `a9c669c` (v0.1.8 + 2026-11-02 후속 커밋 3건: 스냅샷 순서·서브트리 탐색, 빈 Qt 자식 목록, 타깃별 세션 직렬화)
- 방식: 문서 확인 → CodeGraph 탐색 → 핵심 파일 직접 열람 → 테스트·네이티브 셀프테스트 실행 → 이슈별 반증 시도
- 범위 밖: 코드 수정 없음. 실제 카카오톡 대상 실기 스크립트는 실행하지 않음(아래 3절)
- 이전 감사(2026-10-30, ISSUE-001~011)는 조치 완료 기록과 함께 git 이력(`a5433ef`의 `PROJECT_AUDIT.md`)에 있다. 이번 문서는 현재 트리 기준으로 새로 작성했다

## 0. 조치 현황 (2026-11-02, 본 감사 후속 수정)

아래 본문(1~9절)은 감사 시점(`a9c669c`) 기준 기록이며 그대로 둔다. 조치 결과만 여기에 적는다.

| 항목 | 조치 | 검증 |
| :--- | :--- | :--- |
| ISSUE-001 | 차단 의도를 `qt6_settings.json`의 `blocking_enabled`(구버전 파일은 켜짐)로 영속 저장한다. 트레이 [차단 켜기/끄기]·[숨긴 창 복원]·[지금 광고 적용]이 저장하고, 트레이 상주는 시작 시 이 값을 따른다(`resolve_apply_mode`). 시작프로그램은 항상 `"<exe>" --tray`로 등록한다. 구버전 `--tray --shadow` 등록은 상주 시작 때 의도 꺼짐으로 옮긴 뒤 다시 쓴다(`migrate_legacy_startup_mode`). CLI `--register-startup --shadow`는 의도 꺼짐으로 기록한다 | 단위 테스트: 토글·복원 영속, 의도 해석 5조합, 구버전 등록 감지, 등록 명령줄에 모드 없음, 구버전 설정 기본값 |
| ISSUE-002 | payload `qt_run_on_gui`가 IDLE→SETUP CAS로 동시 진입을 거부한다(`marshal-busy`, RES_FENCE). injector는 `unload_unsafe` 이후 OP_RESTORE를 보내지 않고 `RESTORE_FAILED(reason=op-stuck)`를 기록한다 | `marshal_selftest` case 4 추가. 수정 전 `qtlive.c`로 빌드하면 case 4 실패(2초 대기 후 잘못된 결과), 수정 후 통과 |
| ISSUE-003 | 레이아웃 정리 경로에서는 툴팁·메뉴 헤더가 "레이아웃 정리 유지 중/정리 대기"를 보인다. `--no-reflow`·차단 꺼짐은 기존 카운터를 유지한다 | `status.rs`·`round.rs` 단위 테스트 |
| ISSUE-004 | OP_RESTORE가 RES_STALE(트리에 다른 Loader)을 돌려주면 새 상태 `LOADER_REPLACED`로 정상 종료한다. Rust는 이를 정상 종료로 보고 실패 예산·풍선 없이 곧바로 다시 적용한다. 상태 계약이 바뀌어 프로토콜을 `qt6-reflow/2`로 올렸다(Rust·C·CI·빌드 스크립트 동기화) | 프로토콜·상태 문자열 일치 테스트, 정상 종료 상태 테스트 |
| G1 | 트레이 [업데이트 설치 (vX)] 메뉴 추가(확인으로 새 버전을 찾았을 때만 활성). 누르면 `--update` 프로세스를 띄우고, 그 프로세스가 상주를 복원·종료한 뒤 교체한다. `--update`가 실패하면 멈췄던 상주를 다시 띄우고(뮤텍스 해제를 최대 15초 대기), 콘솔이 없으면 메시지 박스로 알린다 | 단위 테스트: 설치 메뉴 전제·성공·실패, 일시 확인 실패가 찾은 버전을 지우지 않음 |
| G3 | ISSUE-001 조치로 해결: 업데이트 후 재실행도 저장된 의도로 시작한다 | 위와 같음 |
| G4 | 세션의 헬퍼 정지를 트레이를 펌프하는 `WatchSession::stop_reflow`로 통일(드리프트·재시작·대상 종료·실패 기록·토글) | 컴파일·기존 테스트 |
| G5 | 검증 통과 후 차단을 켜면 남은 `suspended`/`suspend_streak`도 해제(`enable_blocking_verified`) | 단위 테스트 |
| G6 | 트리 탐색 자식 버퍼를 512 고정에서 `QLIST_MAX_ITEMS`(정적)로 확대 | `walk_selftest`에 자식 600개 사례 추가. 수정 전 코드에서 실패, 수정 후 통과 |
| D1·D2 | README 트레이 표시·메뉴·업데이트 절차(트레이 설치, `--update`, 헬퍼는 ZIP 재설치 필요)·재부팅 시 의도 유지 설명 갱신 | — |
| D3 | 동작은 유지(반증 결과 오탐 불가)하고 `snapshot.rs` 주석과 `QT6_QUALITY_GATES.md` I06 정의를 실제 의미로 정정 | — |
| D4 | `settings.rs` `watch_on_startup` 주석 정정 | — |
| D5 | `main`과 같은 순서(정규화 → 상주 판정)로 최종 경로를 검증하는 `main_routing_after_normalization` 테스트 추가, 기존 테스트 주석 정정 | 단위 테스트 |

**하지 않은 것과 이유**

- G2(업데이터 자체 갱신): 매니페스트·서명 형식과 구버전 클라이언트 호환을 바꾸는 릴리스 프로토콜 변경이라 이번 범위에서 뺐다. 기존 헬퍼 프로토콜 대조가 호환되지 않는 조합을 막고, README에 ZIP 재설치 절차를 적었다.
- G7(다중 카카오톡 프로세스): 카카오톡이 다중 실행을 지원하지 않는 추정 사항이라 코드를 바꾸지 않았다.
- G8·G9: 설계상 fail-closed이거나 실기 검증 범위 문제라 코드 변경 대상이 아니다.
- Phase 3의 상주 루프 오케스트레이션 분리(7절 9번)와 injector `run_remote_op` 주입 구조(10번)는 큰 구조 변경이라 하지 않았다. 대신 ISSUE-002·G6은 네이티브 셀프테스트로, ISSUE-001·003·G1·G5는 세션 단위 테스트로 고정했다.

**검증 결과**: `cargo fmt`, `cargo clippy --workspace --all-targets -D warnings` 통과. `cargo test --workspace` 192개 통과(기존 178 + 신규 14), `sign_update` 예제 4개 통과. `build_native_reflow.ps1` 셀프테스트 전부 통과. 릴리스 빌드 후 `--self-check` 정상(`bundled_runtime: true`). 실제 카카오톡 대상 `live_reflow_check.ps1`은 실행하지 않았다(실사용 앱에 변경을 적용하므로 사용자가 직접 실행해야 한다).

---

## 1. Executive Summary

### 프로젝트 전체 상태

Windows 전용 Rust 도구로, 카카오톡 PC 베타(Qt6, `KakaoTalkUI.exe`)의 하단 광고 영역을 없애고 채팅 목록을 넓힌다. 기본 경로는 MSVC 네이티브 헬퍼가 검증된 카카오톡 프로세스에 payload DLL을 주입해 QML `bannerLoader`를 숨기는 방식이다. 대체 경로(`--no-reflow`)는 외부에서 광고 HWND를 `SW_HIDE`로 숨긴다.

설계가 fail-closed로 일관된다. 해시 핀(exe + Qt DLL 4종), Authenticode 검증, 단일 인스턴스·PID별 세션 뮤텍스, 저널 기반 소유분 복원, 서명된 업데이트 매니페스트, rename-rename 교체 트랜잭션이 모두 갖춰져 있다. 이전 감사 지적 11건과 2026-11-02 로그 분석 결과도 코드에 반영되어 있다. 테스트는 Rust 178개 + 예제 4개 + 네이티브 셀프테스트 6종이 모두 통과한다.

### 전체 위험도

**Low–Medium.** Critical·High 이슈는 찾지 못했다. 남은 문제는 특정 조건에서의 상태 불일치나 오보고(Medium 2건, Low 2건)다. 기능 자체를 망가뜨리거나 데이터를 손상시키는 결함은 없다.

### 가장 중요한 문제

1. [ISSUE-001] 로그인 자동 시작의 실행 모드(`--shadow` 여부)가 등록 시점에 고정됨: 나중에 차단을 켜거나 꺼도 반영되지 않고, 체크 표시도 모드를 보여주지 않음 (Medium / Confirmed)
2. [ISSUE-002] 원격 op가 30초를 넘기면 injector가 같은 payload에 다음 op(OP_RESTORE)를 그대로 보냄: payload의 단일 비행 전제(static `g_call`/`g_hook`/`g_nodes`)가 깨져 복원 결과를 잘못 보고할 수 있음 (Medium / Likely, 발생 확률 낮음)
3. [ISSUE-003] 기본(리플로우) 모드에서 트레이 툴팁·메뉴 헤더의 "광고 N건·숨김 N건"이 갱신되지 않음. README 설명과 다름 (Low / Confirmed)
4. [ISSUE-004] Loader가 교체되는 정상 상황이 "Restore failed; restart KakaoTalk" 실패로 보고되고 재시도 예산을 씀 (Low / Likely)

### 데이터 손상/유실 가능성

**사실상 없음.** 사용자 데이터(채팅·카카오톡 파일·시스템 설정)는 건드리지 않는다. 앱 자체 상태 파일(저널·설정)은 임시파일 + `sync_all` + rename으로 저장하고, 손상되면 `.corrupt-*.bak`으로 옮긴 뒤 기본값으로 시작한다. 업데이트는 서명 매니페스트 → 다운로드 해시 → 교체 직전 재해시 → 백업 해시 사이드카 → 준비 handshake 실패 시 롤백 순서로 보호된다. ISSUE-002가 터지더라도 결과는 "레이아웃이 복원되지 않은 채 RESTORED로 기록"하는 수준이고, 카카오톡을 재시작하면 원상태로 돌아간다.

### 가장 먼저 수정할 영역

1. 시작프로그램 등록 모드와 `apply_mode`의 동기화 (`commands/watch/round.rs`, `commands/startup.rs`)
2. injector의 `unload_unsafe` 이후 원격 op 차단 (`native/reflow/injector.c`)
3. 리플로우 모드의 트레이 카운터 의미 정리 (`commands/watch/round.rs`, `qt6-win32/src/tray/status.rs`)

---

## 2. Project Understanding

### 프로젝트 목적

README 기준: 카카오톡 PC 베타(Qt6) 전용 광고 차단기. 설치·관리자 권한 없이 더블클릭으로 트레이에 상주하며, 하단 광고와 빈 공간을 없애고 종료할 때 원래대로 복원한다. `CLAUDE.md`·`AGENTS.md`는 저장소에 없다. 개발 규칙은 `QT6_QUALITY_GATES.md`(I01~I16 불변식), `docs/ARCHITECTURE_AND_HANDOFF_PLAN.md`, `docs/RELEASE.md`에 있다.

### 주요 entrypoint

| Entrypoint | 역할 |
| :--- | :--- |
| `crates/qt6-app/src/main.rs` `main` | CLI 파싱 → `normalize_default_mode` → 명령 분기. 인자 없이 실행하면 `watch + apply`(트레이 상주 + 리플로우) |
| `crates/qt6-app/src/commands/watch/mod.rs` `run_watch` | 상주 루프 (트레이·후크·라운드·teardown) |
| `native/reflow/injector.c` `wmain` | 내장 헬퍼 `qt6-reflow-<digest>.exe`. 검증 → 주입 → inspect/apply → hold 루프 → restore |
| `native/reflow/payload.c` `ReflowOp` | 카카오톡 프로세스 안에서 실행되는 유일한 export. GUI 스레드로 마샬링해 Qt 트리 탐색·`setVisible` 수행 |
| `crates/qt6-updater/src/main.rs` | 셀프 업데이트 헬퍼 (교체 / `--recover` / `--protocol-version`) |
| `crates/qt6-app/examples/sign_update.rs` | 오프라인 매니페스트 서명 도구 |

### 핵심 모듈

| 모듈 | 책임 |
| :--- | :--- |
| `qt6-core` | 순수 판정(`evaluate_with_profile`, 신호 5종 결합), 프로파일 스키마 |
| `qt6-win32` | Win32 어댑터(스냅샷·창 조작·프로세스·서명·트레이·시작프로그램 레지스트리·뮤텍스) |
| `qt6-engine` | 안전 게이트(`decide`), 상태 기계(`Engine`), 복원 저널, 타깃 검증 |
| `qt6-app` | CLI·상주 세션·리플로우 런타임(`reflow.rs`)·업데이트·로그·설정 |
| `qt6-updater` | rename-rename 교체, 백업 해시 사이드카, 준비 handshake, 롤백 |
| `native/reflow` | injector EXE + payload DLL(리소스로 내장, 해시 핀) |

### 데이터 저장 방식

- `%APPDATA%\KakaoTalkQt6AdBlocker\`: `qt6_settings.json`(시작프로그램 의도 사본), `restore_journal.json`(레거시 HWND 은닉 저널), `qt6_adblock.log`(1MB × 3세대), `watch-stop.request`
- `%APPDATA%\...\reflow-runtime\`: 헬퍼 EXE·payload DLL(다이제스트 이름), `qt-reflow-state.json`(세션 id + 상태), `qt-reflow.stop`, `runtime.log`, inspect/apply/restored 산출물
- `HKCU\...\Run` + `StartupApproved\Run`: 로그인 자동 시작
- `%TEMP%`: 업데이트 스테이징, `qt6adb-update.lock`(2시간 이상 지나면 회수)
- DB는 없다

### 외부 의존성

`windows` 0.62, `ureq` 3.4(HTTPS, 타임아웃·재시도), `ed25519-dalek` 3.0(매니페스트 서명), `sha2`, `serde_json`, `clap`, `crossbeam-channel`. 네이티브 쪽은 MSVC + Windows SDK(`rc.exe`)만 쓴다. 대상인 카카오톡 Qt 6.10.3 DLL의 C++ mangled export에 직접 바인딩한다.

### 핵심 실행 흐름

**기본(리플로우) 경로**

```
main → normalize_default_mode(watch+apply) → run_watch
  → WatchSession::begin
      (단일 인스턴스·설정 뮤텍스 → 데스크톱 바인딩 → 시작프로그램 자가복구
       → 트레이 → 타깃 탐색/대기 → verify_current_build → 후크 스레드
       → 비정상 종료 흔적 정리 → 저널 로드)
  → loop:
      pump_tray → wait_for_event → refresh_target_on_restart → check_drift
      → dispatch_menu / handle_menu_restore → plan_round
      → run_reflow_step → ReflowRuntime::ensure_running
          → (헬퍼 EXE 해시 스테이징 → --protocol-version → spawn --apply --hold)
          → injector: verified_image → acquire_target_lock(PID 뮤텍스) → acquire_lock(파일)
                      → stage_payload_dll → LoadLibrary 원격 스레드
                      → OP_INSPECT → OP_APPLY → 1초 후 OP_INSPECT(기하 검증)
                      → state=APPLIED_EXPERIMENT → hold(600ms마다 OP_MAINTAIN)
          ← Rust는 state 파일의 session_id·status로 적용 여부 판단
  → teardown: stop_with(stop 파일 → RESTORED 대기 15초) → 저널 복원 → exit(0|5)
```

**레거시 경로(`--no-reflow`)**

```
run_legacy_apply_step → detect_respawns → Engine::apply
  → collect_snapshot(PID 필터 → 상한 512 → 서브트리 AdFit 토큰 깊이 6)
  → evaluate_with_profile → gate::decide(I01~I16) → 생존·소유 재확인
  → hide_window → journal.record_hide → save(fsync)
```

**업데이트 경로**

```
--update → check_for_update(서명·만료·URL 핀) → stop_running_watcher(복원·종료)
  → prepare_update(락 → 헬퍼 스테이징 → 프로토콜 대조 → 스트리밍 다운로드+해시)
  → launch_helper → exit(0)
  → qt6-updater: 부모 종료 대기 → 중단 복구 → 재해시 → PreparedInstall.commit
               → 새 앱 준비 handshake(60초) → 실패 시 롤백
```

---

## 3. Audit Coverage & Limitations

### 직접 확인한 주요 모듈

전체 열람: `reflow.rs`(상단 345행), `watch/mod.rs`, `watch/session.rs`, `watch/round.rs`, `engine/state.rs`, `engine/journal.rs`, `engine/gate.rs`, `win32/snapshot.rs`, `core/evaluate.rs`, `native/reflow/injector.c`, `payload.c`, `qtlive.c`, `update/staging.rs`, `updater/main.rs`, `updater/lib.rs`(교체·handshake), `updater/transaction.rs`(상단), `runtime/instance.rs`, `runtime/target.rs`, `runtime/profile.rs`, `cli/modes.rs`, `main.rs`, `commands/{apply,restore,stop,update_cmd,startup}.rs`, `win32/single_instance.rs`, `win32/tray/status.rs`, `tray/mod.rs`(창 프로시저), `log.rs`, `settings.rs`(상단), `config.rs`.

부분 확인: `win32/startup.rs`(상태 판정), `win32/process.rs`(시작시각·PID 열거), `update/http.rs`(타임아웃·재시도), `update/manifest.rs`(함수 목록), CI·빌드 스크립트, `docs/reflow-empty-list-regression.md`.

### CodeGraph로 분석한 호출 관계

- `codegraph_explore`를 1회 호출해 `run_watch → handle_menu_restore → Engine::restore` 흐름, `ReflowRuntime`·`stop_with`·`Session`·`acquire_target_lock` 원문과 blast radius를 확인했다. CodeGraph는 `run_watch`, `WatchSession`에 대해 "3홉 이내 테스트 없음"으로 보고했다. 상주 루프 오케스트레이션 자체는 단위 테스트가 없다는 뜻이고, 직접 확인한 결과와 같다.
- 나머지 caller/callee는 직접 열람과 grep으로 보완했다(`register_login_startup`, `ConfigMutex::acquire` 등 사용처 전수 확인).
- 한계: Rust ↔ native 경계(state 파일·stop 파일·CLI 인자)와 native ↔ Qt 경계(mangled export 호출)는 그래프 엣지로 잡히지 않는다. 이 구간은 수작업으로 추적했다.

### 실행한 테스트

| 명령 | 결과 |
| :--- | :--- |
| `cargo test --workspace` | **178 passed, 0 failed** (qt6-app lib 34 / bin 27 / profile_cli 5, core 3+2+13, engine safety 21 / verifier 4, updater lib 5 / bin 2 / swap 29, win32 lib 23 / fake_snapshot 5 / startup_state 5) |
| `cargo test -p qt6-app --example sign_update` | **4 passed** |
| `scripts/build_native_reflow.ps1` | **성공**. walk·session lock·protocol·fence·sha256·GUI marshal 셀프테스트 모두 OK (`target/reflow-helper/qt6-reflow.exe` 재생성, 추적 파일 변경 없음) |

실행하지 않은 것: `cargo clippy`, `cargo fmt --check`, `scripts/live_reflow_check.ps1`, `scripts/live_apply_check.ps1`. 마지막 둘은 실제 카카오톡에 변경을 적용하므로 감사 제약(실사용 환경 변경 금지)에 따라 실행하지 않았다.

### 확인하지 못한 환경

- 실제 카카오톡 26.9.2.447 프로세스에 대한 주입·hold·복원 동작(문서상 실기 기록 `docs/reflow-empty-list-regression.md`, `evidence/public/*`만 참고)
- GitHub Releases 네트워크 경로, 실제 서명키 교체 시나리오
- 고DPI·다중 모니터·장시간(수일) 상주, 로그오프·절전 복귀
- 다른 Windows 빌드(테스트 호스트는 Windows 11 26300 1대)

### 분석상의 한계

- ISSUE-002는 코드 흐름으로 경로를 확인했지만 재현하지는 못했다. 30초 넘게 걸리는 원격 op를 만들려면 실제 대상에서 GUI 스레드를 정지시켜야 한다.
- Qt 내부 구조(QList·QString 레이아웃, vtable 첫 슬롯이 `metaObject`라는 가정)는 프로파일에 고정된 Qt 6.10.3에서만 유효하다. 해시 핀이 다른 빌드를 막으므로 이번 감사에서는 전제로 받아들였다.

---

## 4. High-Risk Issues

### [ISSUE-001] 로그인 자동 시작 실행 모드가 등록 시점의 차단 상태로 고정됨

- **위치:** `crates/qt6-app/src/commands/watch/round.rs` `handle_menu_startup`(414–432), `handle_menu_toggle_enabled`(389–408) / `crates/qt6-app/src/commands/startup.rs` `startup_command_line`(10–18), `heal_login_startup_if_wanted`(95–118) / `crates/qt6-win32/src/startup.rs` `effective_startup_state`(105–121)
- **우선순위:** Medium
- **신뢰도:** Confirmed (코드 흐름)
- **문제:** 트레이 [시작프로그램 등록]은 그 순간의 `apply_mode`로 `"<exe>" --tray` 또는 `"<exe>" --tray --shadow`를 Run 키에 쓴다. 이후 [차단 끄기/켜기]는 `apply_mode`만 바꾸고 Run 키를 다시 쓰지 않는다. 등록 상태 판정(`effective_startup_state`)은 exe 경로만 비교하고 인자는 보지 않으므로, 메뉴 체크(✓)는 등록 모드가 현재 의도와 달라도 그대로 켜져 있다.
- **발생 조건:** (a) 차단을 잠시 끈 상태(README 표현으로 "일시 중지")에서 시작프로그램을 등록하고, 나중에 차단을 다시 켠다. (b) 반대로 차단 중에 등록하고 나중에 끈다.
- **영향:** (a)는 재부팅할 때마다 관찰 전용(`--shadow`)으로 떠서 광고가 차단되지 않는다. 트레이에 OFF로 표시되지만 사용자는 등록 후 "켜 두었다"고 생각한다. (b)는 사용자가 끈 차단이 재부팅 후 다시 켜진다. 어느 쪽도 데이터 손상은 없고, 다시 등록하면 해결된다.
- **근거:** `round.rs:424` `register_login_startup(startup_registers_shadow(session))`는 등록할 때만 호출된다. `register_login_startup`의 호출부는 `round.rs:424`, `startup.rs:108`(Stale/Missing 자가복구), `startup.rs:141`(CLI) 세 곳뿐이다(grep 전수). `handle_menu_toggle_enabled`에는 Run 키 갱신이 없다. `effective_startup_state`는 `run_command_exe(command)`로 exe만 뽑아 `same_executable`로 비교한다.
- **반증 확인:** 상주 시작 때 자가복구(`heal_login_startup_if_wanted`)가 있지만 `Missing·Stale`일 때만 동작하고, 등록이 `Current`이면 손대지 않는다. 그래서 모드 불일치는 고쳐지지 않는다. `round.rs`의 doc 주석("차단을 켜 두었으면 정리 모드, 껐으면 관찰 모드")은 등록 순간의 의도만 다루며, 이후 토글과 동기화한다는 보장은 없다. 테스트 `reflow_failure_keeps_user_intent_and_startup_mode`도 `startup_registers_shadow`의 반환값만 검증하고 Run 키 동기화는 다루지 않는다.
- **호출/영향 범위:** `dispatch_menu → handle_menu_startup / handle_menu_toggle_enabled`, `WatchSession::begin → heal_login_startup_if_wanted`, `tray_snapshot.startup ← login_startup_registered`. 영향 모듈: qt6-app(watch, startup), qt6-win32(startup)
- **권장 수정 방향:** 둘 중 하나를 고른다. (1) 등록 상태가 `Current`일 때 `handle_menu_toggle_enabled`에서 새 모드로 Run 키를 다시 쓴다. (2) 시작프로그램은 항상 `--tray`로 등록하고, 차단 의도는 `qt6_settings.json`에 영속 저장해 다음 기동 때 복원한다. (2)가 업데이트 후 재실행(5절 G3)과도 일관된다. 아울러 상태 판정에 "모드 불일치"를 구분해 체크 표시나 상태 줄에 드러낸다.
- **필요한 회귀 테스트:** 순수 함수로 분리한 뒤 다음을 검증한다. `apply_mode=false`에서 등록 → `apply_mode=true`로 토글 → 등록 명령줄에 `--shadow`가 없어야 한다. 반대 방향도 같다. `effective_startup_state`에 `--shadow` 등록 + 현재 의도 apply를 넣으면 "Current"가 아닌 별도 상태(또는 불일치 플래그)가 나와야 한다.

### [ISSUE-002] 원격 op 타임아웃 후 같은 payload에 후속 op를 보내 단일 비행 전제가 깨짐

- **위치:** `native/reflow/injector.c` `run_remote_op`(528–536), hold 루프(945–962), `restore_tail`(991–1016) / `native/reflow/qtlive.c` `g_call`·`g_call_state`·`g_hook`(409–416), `qt_run_on_gui`(436–492) / `native/reflow/payload.c` `g_nodes`(28), `qt_walk_body`의 `static seen/stack`(304–305)
- **우선순위:** Medium
- **신뢰도:** Likely (경로는 코드로 확인, 재현은 못 함. 발생 확률 낮음)
- **문제:** `run_remote_op`는 원격 스레드가 30초 안에 끝나지 않으면 `unload_unsafe=1`로 표시하고 -1을 돌려준다. 그 스레드는 카카오톡 안에서 계속 돌 수 있다. 그런데 hold 루프는 `op_rc`가 `RES_MARSHAL_TIMEOUT`(5)이 아니면 곧바로 `REIDENTIFY → restore_tail`로 가서 OP_RESTORE용 원격 스레드를 새로 만든다. 초기 적용 단계의 `post-apply inspect` 타임아웃도 `restore_and_fail`로 같은 일을 한다. payload는 "injector가 op를 직렬화한다"는 전제로 `g_call`, `g_hook`, `g_nodes`, `seen`, `stack`을 static 하나로 공유한다(`qtlive.c:397-402` 주석, `qtlive.c:302-303` 주석).
- **발생 조건:** 원격 op 하나가 30초를 넘겨야 한다. `SendMessageTimeoutW`는 5초로 묶여 있으므로, (a) GUI 스레드가 우리 `work()`를 실행하는 도중 25초 넘게 멈추거나 (b) 원격 스레드 시작 자체가 로더 락 등으로 30초 넘게 지연될 때만 생긴다. 일반 사용에서는 드물다.
- **영향:** 두 번째 스레드는 `g_call_state`를 `RUNNING`에서 `PENDING`으로 덮어쓰고 `g_hook`도 덮어쓴다. 그 결과로 나올 수 있는 경우는 다음과 같다.
  - 첫 `work()`가 끝나며 쓴 `g_call.status`(예: RES_OK)를 두 번째 호출이 자기 결과로 읽는다. 실제로 실행되지 않은 RESTORE가 성공으로 보고되고 state가 `RESTORED`가 된다. 레이아웃은 숨겨진 채 남고, payload는 `unload_unsafe` 때문에 언로드되지 않는다.
  - 첫 스레드가 덮어써진 `g_hook`(두 번째 스레드의 훅)을 해제하면서 원래 자기 훅 핸들이 카카오톡 GUI 스레드에 남는다. 훅 프로시저는 상태가 `PENDING`이 아니면 건너뛰므로 크래시로 이어지지는 않는다.
  - Rust 쪽은 `RESTORED`를 정상 종료로 받아들인다(`reflow.rs:388`). 다음 기동의 비정상 종료 감지(`detect_unclean_shutdown`)도 이 상태를 놓친다.
  카카오톡을 재시작하면 원상태로 돌아가므로 데이터 손상은 아니다.
- **근거:** `injector.c:946-951`: 타임아웃 허용은 `op_rc == RES_MARSHAL_TIMEOUT && !sess.unload_unsafe`일 때만 적용된다. `run_remote_op` 타임아웃은 -1을 돌려주므로 바로 952행 실패 분기로 간다. `injector.c:999`: `restore_tail`은 `sess.unload_unsafe`를 확인하지 않고 `run_remote_op(&sess, &res)`를 호출한다. `qtlive.c:457-461`은 이미 진행 중인 호출이 있는지 확인하지 않고 `g_call`을 덮어쓴 뒤 `InterlockedExchange(..., MARSHAL_PENDING)`을 실행한다.
- **반증 확인:** (1) `acquire_target_lock`(PID 뮤텍스)과 파일 락은 프로세스 사이 직렬화만 보장한다. 같은 injector 안의 연속 op는 막지 않는다. (2) `unload_unsafe`는 언로드만 막고 후속 op 발행은 막지 않는다(`unload_payload` 486–490). (3) payload의 상태 CAS는 늦게 도착한 메시지(ABANDONED)만 다루고, 동시 진입 두 개는 다루지 않는다. (4) `marshal_selftest.c`는 단일 호출과 타임아웃을 검사할 뿐 이 경로는 다루지 않는다.
- **호출/영향 범위:** `wmain`(hold·restore_tail·restore_and_fail) → `run_remote_op` → 원격 `ReflowOp` → `qt_run_on_gui` → `reflow_hook_proc`. Rust 쪽 영향: `ReflowRuntime::stop_with`, `state_is`, `detect_unclean_shutdown`
- **권장 수정 방향:** `sess.unload_unsafe`가 켜지면 그 세션에서는 원격 op를 더 보내지 않는다. 대신 `RESTORE_FAILED`(또는 새 상태 `OP_STUCK`)를 기록하고 detach만 한다. 그러면 Rust는 실패로 처리하고, 다음 시작의 adopt 경로가 레이아웃을 이어받는다. payload 쪽도 `qt_run_on_gui` 진입 때 `InterlockedCompareExchange(&g_call_state, PENDING, IDLE)`로 동시 진입을 거부하는 방어선을 하나 더 둔다.
- **필요한 회귀 테스트:** `marshal_selftest.c` 확장. 첫 `work()`가 이벤트를 기다리며 멈춘 동안 두 번째 `qt_run_on_gui`를 호출하면 두 번째는 즉시 RES_FENCE를 돌려줘야 하고, 첫 호출 결과는 첫 호출자에게만 가야 한다. injector 쪽은 `run_remote_op`를 주입 가능한 함수 포인터로 빼낸 뒤, 타임아웃 후 OP_RESTORE를 보내지 않고 state가 `RESTORED`가 아님을 검사한다.

### [ISSUE-003] 리플로우 모드에서 트레이 "광고 N건·숨김 N건"이 갱신되지 않음

- **위치:** `crates/qt6-app/src/commands/watch/mod.rs` 라운드 분기(71–84) / `round.rs` `run_shadow_step`(328–352), `tray_snapshot`(356–368) / `crates/qt6-win32/src/tray/status.rs` `tray_tooltip`·`tray_menu_lines`(27–80)
- **우선순위:** Low
- **신뢰도:** Confirmed (코드 흐름)
- **문제:** `confirmed_last`는 `run_shadow_step`에서만, `hidden_total`은 `run_legacy_apply_step`에서만 갱신된다. 기본 모드(`apply_mode && !no_reflow`)에서 리플로우가 정상이면 매 라운드 `run_reflow_step`만 실행된다. 그래서 툴팁과 메뉴 헤더에는 계속 "광고 0건 · 숨김 0건"이 나오거나, 백오프 중 마지막 shadow 라운드의 값이 그대로 남는다.
- **발생 조건:** 기본 실행(더블클릭·시작프로그램)에서 차단이 정상 동작하는 동안 늘 발생한다.
- **영향:** README의 "아이콘 마우스 오버: … 차단된 광고 건수를 한눈에 확인"과 메뉴 예시("차단 ON · 광고 1건 정리 완료")와 맞지 않는다. 사용자가 차단이 안 된다고 오해하거나 잘못된 버그 보고를 낼 수 있다. 기능 자체에는 영향이 없다.
- **근거:** `mod.rs:71-77`: 리플로우가 `due`이면 `run_reflow_step`만 실행된다. `run_reflow_step`(209–242)은 `confirmed_last`·`hidden_total`을 건드리지 않는다. `main_missing`도 `Engine::shadow/apply`에서만 갱신되므로 리플로우 모드에서는 낡은 값이 남는다.
- **반증 확인:** 메뉴의 `last_status`에는 "하단 광고 영역 제거 · 채팅 목록 확장 중"이 정상으로 나온다. 다만 툴팁과 헤더 첫 줄은 카운터를 보여주고 상태 문구는 보여주지 않는다(`tray_tooltip`). 리플로우 모드에서 카운터를 대체하는 값은 없다.
- **호출/영향 범위:** `run_watch → run_reflow_step / run_shadow_step → sync_tooltip → tray_snapshot → tray_tooltip / tray_menu_lines`
- **권장 수정 방향:** 리플로우 모드용 지표를 둔다. 예를 들어 헬퍼의 `maintenance_count`나 "레이아웃 정리 유지 중 N분"을 state 파일로 전달해 표시하고, 리플로우 모드에서는 "광고/숨김" 카운터를 숨긴다. 그게 아니면 README의 툴팁·메뉴 설명을 실제 표시 형식에 맞춘다.
- **필요한 회귀 테스트:** `tray_snapshot` 단위 테스트. `apply_mode=true, no_reflow=false`이고 리플로우 성공 상태인 세션에서 툴팁이 "광고 0건"을 포함하지 않아야 한다(또는 리플로우 지표를 포함해야 한다).

### [ISSUE-004] Loader 교체(REIDENTIFY)가 "Restore failed; restart KakaoTalk" 실패로 보고됨

- **위치:** `native/reflow/injector.c` hold 루프(952–961) → `restore_tail`(999–1003) / `native/reflow/payload.c` `work_restore`(273–285) / `crates/qt6-app/src/reflow.rs` `describe_helper_exit`(64–70) / `round.rs` `record_reflow_failure`(250–269)
- **우선순위:** Low
- **신뢰도:** Likely (흐름은 코드로 확인. 실제 Loader 교체 빈도는 미확인)
- **문제:** `OP_MAINTAIN`이 `loader-invalid`(소유 Loader 계통이 바뀜)를 보고하면 injector는 `REIDENTIFY_REQUIRED`를 쓴 뒤 곧바로 `restore_tail`에서 **옛 `loader_ptr`**로 OP_RESTORE를 보낸다. 새 트리에서는 포인터가 다르므로 `work_restore`가 `RES_STALE`로 거부한다. injector는 `"Restore failed; restart KakaoTalk to reset its original QML"`과 `RESTORE_FAILED`를 남기고 exit 1로 끝난다. Rust는 이 마지막 stderr 줄을 첫 실패 풍선으로 그대로 보여준다.
- **발생 조건:** 카카오톡이 `MainWindowContent`나 `bannerLoader`를 다시 만들 때(재로그인, 잠금 해제 등 내부 재생성으로 추정).
- **영향:** 새 Loader는 원래 보이는 상태이므로 실제로 복원할 것이 없다. 5초 뒤 재시도에서 다시 적용되며 자동으로 회복된다. 그럼에도 사용자에게 "카카오톡을 재시작하라"는 잘못된 안내가 뜨고, 재시도 예산(5칸, 120초 안정 시 초기화)을 쓴다. 이런 일이 자주 반복되면 한도에 도달해 수동 재적용 전까지 차단이 멈춘다.
- **근거:** `injector.c:952-961`은 `ST_REIDENTIFY`를 쓰고 `break`한 뒤 968행 `goto restore_tail`로 간다. `restore_tail`은 이유와 상관없이 OP_RESTORE를 보낸다. `payload.c:281-282`는 포인터가 다르면 `RES_STALE`을 돌려준다. `injector.c:1000-1002`는 복원 실패 문구와 `ST_RESTORE_FAILED`를 남긴다. `reflow.rs:47-53`은 runtime.log에서 300자 이하인 마지막 줄을 고른다.
- **반증 확인:** `RES_STALE` 거부 자체는 남의 Loader를 건드리지 않으려는 올바른 fail-closed 동작이다. 문제는 그 결과를 "복원 실패"로 분류하고 사용자에게 안내하는 부분이다. `ReflowRetry`가 백오프로 회복은 시켜 주지만 안내 문구와 예산 소모는 막지 못한다.
- **호출/영향 범위:** injector hold → restore_tail → payload `work_restore`. Rust: `ensure_running → describe_helper_exit → record_reflow_failure → tray.notify`
- **권장 수정 방향:** `loader-invalid` 사유로 hold를 끝낼 때는 OP_RESTORE를 건너뛴다(이미 소유 객체가 사라졌다). 또는 `RES_STALE`을 "복원 불필요(대상 교체)"로 분류해 `TARGET_REPLACED` 같은 별도 상태와 exit 코드를 쓴다. Rust는 이 상태를 실패 예산에서 빼고 즉시 재적용한다.
- **필요한 회귀 테스트:** payload `work_restore`에 다른 `loader_ptr`를 주면 RES_STALE이 나오는지 셀프테스트하고, injector가 이 경우 `RESTORE_FAILED`가 아닌 상태를 쓰는지 검사한다. Rust `ReflowRetry`에는 "교체 사유 실패는 `failures`를 늘리지 않는다"는 단위 테스트를 추가한다.

---

## 5. Potential Functional Gaps

| ID | 분류 | 내용 |
| :--- | :--- | :--- |
| G1 | Confirmed Gap | **트레이에서 업데이트를 적용할 수 없다.** [업데이트 확인]은 "--update를 실행하면…" 안내 풍선만 띄운다(`round.rs:525-527`). 터미널을 쓰지 않는 사용자는 ZIP을 수동으로 받아야 하는데, README FAQ Q4는 이 절차를 설명하지 않는다 |
| G2 | Confirmed Gap | **`qt6-updater.exe` 자체는 셀프 업데이트로 갱신되지 않는다.** 매니페스트 아티팩트는 메인 exe 하나뿐이다(`update.json`). 헬퍼 프로토콜 대조(`verify_helper_protocol`)가 호환되지 않는 조합을 거부하므로 안전하지만, 헬퍼 쪽 수정은 ZIP 재설치로만 배포된다 |
| G3 | Confirmed Gap | **업데이트 후 재실행은 항상 기본(차단) 모드다**(`staging.rs` `relaunch_args_from` → 빈 인자). `--tray --shadow`로 쓰던 사용자는 업데이트 직후 차단 모드로 바뀐다. 코드 주석에 의도가 적혀 있지만 사용자 문서에는 없다. ISSUE-001과 같은 원인(차단 의도가 영속 저장되지 않음)이다 |
| G4 | Likely Gap | **리플로우 정지 대기 중 트레이 무응답.** `ReflowRuntime::stop()`은 idle 콜백이 비어 있다. `record_reflow_failure`, `check_drift`, `handle_menu_toggle_enabled`, `refresh_target_on_restart`, `release_target`는 `stop()`을 써서 헬퍼가 느리면 최대 15초 동안 트레이 메시지를 펌프하지 않는다. teardown과 메뉴 복원은 `stop_with`로 펌프한다 |
| G5 | Likely Gap | **차단 켜기 직후 최대 약 90초 적용 보류.** 이전 드리프트로 `suspended=true`가 남은 상태에서 [차단 켜기]가 검증에 통과하면 `apply_mode`만 켜지고 `suspended`는 그대로 남는다(`round.rs:395-399`). 상태는 "차단 시작"인데 실제 적용은 30초 간격 드리프트 검사를 3회 통과한 뒤에야 재개된다 |
| G6 | 추정 | **Qt 아이템 하나의 자식이 512개를 넘으면 트리 탐색 전체가 거부된다**(`qtlive.c:316,350` `kids[512]`, `qlist_items`의 `size > cap`). 2026-11-02 실측(2,065 노드)에서는 문제가 없었다. 카카오톡 UI가 큰 Repeater를 쓰게 되면 차단이 fail-closed로 멈출 수 있다. 현재 버그는 아니다 |
| G7 | 추정 | **카카오톡 프로세스가 여럿이면 첫 PID에 고정된다**(`runtime/target.rs` `discover_target_pid`). 로그는 남긴다(`session.rs:150-156`). 카카오톡이 다중 실행을 지원하지 않으므로 현실적인 위험은 낮다 |
| G8 | Confirmed Gap (설계) | **카카오톡이 자체 업데이트하면 해시 핀 때문에 관찰 전용으로 바뀐다.** 이것은 의도된 fail-closed다. 새 빌드에 대응하려면 새 프로파일과 새 릴리스가 필요하고, 그 사이에는 차단이 멈춘다. 트레이 알림으로 안내는 한다 |
| G9 | 추정 | 장시간 상주, DPI 변경, 다중 모니터, 절전 복귀 이후의 리플로우 유지는 실기 기록 범위(단일 세션·100% DPI) 밖이다 |

---

## 6. Documentation Mismatches

| # | 문서 위치 | 문서 내용 | 실제 구현 |
| :--- | :--- | :--- | :--- |
| D1 | README 77행, 81–97행 | 툴팁에서 "차단된 광고 건수" 확인, 메뉴 헤더 예시 "차단 ON · 광고 1건 정리 완료" | 헤더 형식은 "차단 ON · N라운드 · 광고 N건 · 숨김 N건"이고, 기본(리플로우) 모드에서는 카운터가 갱신되지 않는다(ISSUE-003) |
| D2 | README 126행 (FAQ Q4) | "[업데이트 확인]을 누르면 … `qt6-updater.exe`가 안전한 업데이트를 지원" | 트레이는 확인만 한다. 적용은 터미널 `--update`가 필요한데, README 터미널 팁에도 `--update`가 없다(G1) |
| D3 | `crates/qt6-win32/src/snapshot.rs` 46–49행 주석, `QT6_QUALITY_GATES.md` I06 | 상한 초과분 등 스냅샷 불완전은 "`incomplete`으로 보고해 게이트가 fail-closed로 동작한다" | `Engine::shadow`만 `stats.incomplete`를 게이트에 넘긴다. `Engine::apply`(`state.rs:290-298`)는 노드별 `has_adfit_child.is_none()`만 본다. **반증 결과:** `evaluate_with_profile`이 메인 창·소유자·AdFit 근거를 모두 요구하므로(`evaluate.rs:81-105`), 누락된 창 때문에 `ConfirmedAd` 오탐이 생기지는 않는다. 안전 영향은 없고 주석·문서의 주장만 실제보다 강하다. 수정하려면 apply에도 `snapshot_incomplete`를 넘기거나 주석을 고친다 |
| D4 | `crates/qt6-app/src/settings.rs` `watch_on_startup` doc 주석 | "동작 기준은 레지스트리이며 이 값은 판정에 쓰지 않는다" | `heal_login_startup_if_wanted`(`commands/startup.rs:102-105`)가 이 값을 자가복구 여부의 관문으로 쓴다 |
| D5 | `crates/qt6-app/src/cli/modes.rs` 테스트 `tray_routing_defaults` 주석 | "터미널 기본 호출 → 기존 1회성 shadow 유지" | `main`이 `should_enter_tray` 전에 `normalize_default_mode`를 호출하므로(`main.rs:31, 70`), 실제 터미널 기본 호출은 콘솔 `watch + apply`다. 테스트는 정규화 전의 `Cli`로 `should_enter_tray`를 검증하는데, 운영 경로에는 이런 입력이 들어오지 않는다(8절 참고) |

그 밖의 README 주장(무관리자 실행, 단일 인스턴스 종료 코드 6, Ctrl+C 복원, 카카오톡 재시작 자동 재탐지, 종료 시 복원, `*.exe.old` 처리)은 코드와 일치한다.

---

## 7. Recommended Fix Plan

### Phase 1 — Immediate

이번 감사에서는 데이터 손상이나 심각한 보안 문제를 찾지 못했다. 아래 두 건은 사용자에게 보이는 기능 오동작이거나 대상 프로세스 안의 동시성 결함이라 먼저 처리한다.

1. **ISSUE-001**: 차단 의도를 설정 파일에 영속 저장하고, 시작프로그램은 의도와 무관한 고정 명령줄(`--tray`)로 등록한다. 기동 때 저장된 의도를 복원하면 G3도 함께 해결된다. 단기적으로는 토글할 때 `Current` 등록을 다시 쓰는 것으로 충분하다.
2. **ISSUE-002**: `unload_unsafe` 이후 원격 op 발행을 금지한다(injector). 그리고 `qt_run_on_gui` 진입 시 IDLE→PENDING CAS로 동시 진입을 거부한다(payload).

### Phase 2 — Stability

3. **ISSUE-004**: `loader-invalid`나 `RES_STALE`을 "대상 교체"로 분류해 OP_RESTORE를 생략하고, 재시도 예산과 실패 풍선에서 뺀다.
4. **G4**: `stop()` 호출부를 트레이를 펌프하는 `stop_with`로 통일한다(세션이 펌프 클로저를 주입).
5. **G5**: 차단을 켤 때 검증에 통과하면 `suspended`와 `suspend_streak`도 함께 초기화한다(메뉴 1회 적용 경로와 맞춘다).
6. **D3**: `Engine::apply`에 스냅샷 수준의 `incomplete`를 전달할지 정한다. 전달하면 일시적인 다른 앱 창의 PID 조회 실패로도 그 라운드 은닉이 막히므로, "타깃 PID 범위의 불완전"만 세도록 `collect_snapshot` 집계를 나누는 편이 낫다.

### Phase 3 — Structural

7. **ISSUE-003·D1**: 리플로우 모드 전용 상태 지표(유지 시간, 재숨김 횟수)를 state 파일로 노출하고, 트레이 표시를 모드에 맞게 나눈다. README를 갱신한다.
8. **G1·G2·D2**: 트레이에 [업데이트 설치] 메뉴(상주 감시기 자기 종료 → 헬퍼 인계)를 추가할지 정한다. 매니페스트를 다중 아티팩트(앱 + 헬퍼)로 확장할지도 검토한다. 최소한 README에 `--update` 절차를 적는다.
9. 상주 루프 오케스트레이션(`run_watch`의 라운드 순서)을 백엔드 주입이 가능한 형태로 빼서 테스트 가능하게 만든다. CodeGraph 기준으로 현재 3홉 안에 테스트가 없다.
10. injector의 `run_remote_op`·state 기록을 함수 포인터로 주입할 수 있게 해 hold·restore 상태 전이를 셀프테스트로 고정한다.

---

## 8. Test Recommendations

### Unit

| 대상 | 입력 | 기대 결과 |
| :--- | :--- | :--- |
| 시작프로그램 모드 동기화 (ISSUE-001) | `apply_mode=false`에서 등록 → 토글 ON | 등록 명령줄에 `--shadow` 없음. 반대 방향은 `--shadow` 있음 (또는 의도가 설정에 저장되고 명령줄은 고정) |
| `effective_startup_state` | Run=`"<cur>" --tray --shadow`, 현재 의도 apply | `Current`가 아닌 불일치 상태 또는 플래그 |
| `tray_snapshot` (ISSUE-003) | 리플로우 성공 세션, `confirmed_last=0` | 툴팁에 리플로우 지표가 있거나 "광고 0건" 문구가 없음 |
| `handle_menu_toggle_enabled` (G5) | `suspended=true`, 검증 통과 | `apply_mode=true` 그리고 `suspended=false` |
| `ReflowRetry` (ISSUE-004) | "대상 교체" 사유 실패 3회 | `failures==0`, `due(now)==true` |
| `Engine::apply` (D3) | 타깃 PID 창 513개(상한 초과) + 유효 광고 1개 | 정책 결정에 따라 은닉 0건(fail-closed) 또는 1건이며, 어느 쪽이든 주석과 일치 |

### Integration

- **CLI 라우팅:** `main`과 같은 순서(`normalize_default_mode` 후 `should_enter_tray`)로 `[]`, `["--tray"]`, `["--tray","--shadow"]`를 넣고 콘솔 유무를 조합한다. 최종 분기(run_watch 여부, apply, tray_mode)를 검증한다. 현재 `tray_routing_defaults`가 정규화 전 입력을 검사하는 문제(D5)를 대체한다.
- **ReflowRuntime ↔ 가짜 헬퍼:** `HELPER_BYTES` 대신 주입 가능한 테스트용 EXE(지정 시간 뒤 state 파일을 쓰는 스텁)로 다음을 검증한다. (a) 30초 안에 `APPLIED_EXPERIMENT`가 오면 Ok. (b) state의 `session_id`가 다르면 Err. (c) stop 파일을 받은 뒤 15초 안에 `RESTORED`를 안 쓰면 kill + Err, 그리고 다음 `ensure_running`이 새로 기동함.

### End-to-End (실기, 수동 게이트)

- `live_reflow_check.ps1`에 시나리오를 추가한다. 적용 중 카카오톡 로그아웃 → 재로그인(Loader 교체)을 하면 실패 풍선 없이 재적용되어야 한다(ISSUE-004).
- 트레이 [차단 끄기] → [시작프로그램 등록] → [차단 켜기] → 로그오프·로그인을 하면 차단 ON으로 기동해야 한다(ISSUE-001).

### Concurrency

- `marshal_selftest.c`: 첫 `work()`가 이벤트 대기로 멈춘 상태에서 두 번째 `qt_run_on_gui`를 호출하면 두 번째는 즉시 RES_FENCE를 돌려주고, 첫 호출의 status는 첫 호출자에게만 간다. 훅 핸들은 각자 해제한다(ISSUE-002).
- `--stop` 요청 파일이 `WatchSession::begin`의 stale 요청 삭제(`session.rs:102`)보다 먼저 쓰이는 경합에서 `stop_running_watcher`가 `TimedOut`을 명확히 보고하는지 확인한다(현재 동작 고정용).

### Regression

- 이번에 통과한 셀프테스트(walk·session lock·marshal·fence·sha256·protocol)는 CI에서 계속 유지한다(`ci.yml` "Build native layout runtime" 단계).
- ISSUE-002 수정 후 `run_remote_op` 타임아웃을 흉내 낸 빌드에서 `RESTORED`가 기록되지 않는지 확인하고, 수정 전 조건으로 되돌린 빌드에서는 테스트가 실패하는지 확인한다(기존 `walk_selftest`와 같은 방식).

### Platform-specific

- 고DPI(150%, 200%)에서 `verify_reflow_geometry`의 `main_w/h` 정확 일치 비교가 부동소수 반올림 때문에 오탐하지 않는지 실기로 확인한다.
- 다중 모니터 간 창 이동 중 apply(1초 정착 구간)를 하면 기하 검증이 실패하고 복원되며, 백오프 후 재적용되는지 확인한다.
- 사용자명에 비ASCII 문자가 있는 `%APPDATA%`에서 `--control-dir`(UTF-16 그대로 전달)과 payload 경로 정확 일치(`_wcsicmp`)가 동작하는지 확인한다.

---

## 9. Final Assessment

| 항목 | 평가 | 근거 |
| :--- | :--- | :--- |
| Functional Correctness | **Acceptable** | 핵심 차단·복원 경로는 정확하고 실기 기록과도 맞는다. 시작프로그램 모드 고정(ISSUE-001)과 트레이 카운터(ISSUE-003)는 사용자에게 보이는 오동작이다 |
| Runtime Stability | **Good** | 백오프 재시도, 타깃 재시작 재탐지, 셸 지연 시 트레이 재설치, 로그오프 복원, 단일 인스턴스, PID별 세션 뮤텍스, SEH 방어가 갖춰져 있다. ISSUE-002는 드문 조건에서만 생긴다 |
| Data Integrity | **Good** | 원자 저장 + fsync, 손상 자가치유, 서명·해시 다중 검증, 백업 해시 사이드카, 중단 복구가 있다. 사용자 데이터에는 접근하지 않는다 |
| Error Resilience | **Acceptable** | 대부분 fail-closed로 정리되어 있다. 다만 일부 정상 사건(Loader 교체)을 실패로 분류하고(ISSUE-004), 원격 op 타임아웃 뒤 처리가 전제를 어긴다(ISSUE-002) |
| Cross-platform Robustness | **Acceptable** | Windows 전용이 명시되어 있고 비Windows는 종료 코드 2로 끝난다. Windows 안에서도 단일 빌드·단일 DPI·단일 호스트에서만 검증됐다 |
| Test Confidence | **Acceptable** | 순수 로직·업데이터·스냅샷·네이티브 셀프테스트는 충실하다(178 + 4 + 6종). 상주 루프 오케스트레이션, Rust↔헬퍼 상태 전이, injector hold·restore 경로는 자동 테스트가 없고 수동 실기에 의존한다 |

### 실제로 먼저 수정할 문제 3개

1. **[ISSUE-001]** 시작프로그램 실행 모드를 차단 의도와 동기화한다(의도 영속 저장 + 고정 명령줄). 재부팅 후 차단이 꺼져 있는 사용자 체감 결함이다.
2. **[ISSUE-002]** injector에서 `unload_unsafe` 이후 원격 op를 금지하고, payload `qt_run_on_gui`에 동시 진입 거부 CAS를 둔다. 대상 프로세스 안의 동시성 전제 위반을 막는다.
3. **[ISSUE-004]** Loader 교체를 실패가 아닌 "대상 교체"로 분류한다. 잘못된 "카카오톡 재시작" 안내와 재시도 예산 소모를 없앤다.
