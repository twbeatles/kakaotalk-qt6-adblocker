# Project Audit

감사 기준은 2026-12-02의 `main` (`c8693ee`, v0.1.11)이다. 이전 감사의 이슈 번호와 조치 이력은 §10에 이어서 기록했다.

## 1. Executive Summary

**전체 위험도는 Needs Work다.** 기본 트레이 경로에는 대상 검증, 적용 범위 제한, 실패 시 관찰 모드 전환, 세션별 복원 확인이 있다. 확인된 결함은 업데이트 인계, 비정상 종료, 레거시 복원 기록처럼 상태가 둘 이상의 프로세스나 저장 지점에 걸쳐 바뀌는 구간에 집중된다.

1. **ISSUE-006 · High** — 업데이트 락 획득과 인계에서 배타성이 깨져 두 업데이터가 겹칠 수 있다.
2. **ISSUE-008 · High** — 업데이트 중 두 번째 파일 이동이 실패하면 기본 실행 파일 경로가 비어, 수동 복구 전까지 앱과 자동 시작이 동작하지 않을 수 있다.
3. **ISSUE-005 · Medium** — 단발 `--apply`와 상주 `--no-reflow`에서 은닉이 디스크 저널보다 앞선다. 그 사이에 차단기가 종료되면 같은 카카오톡 세대에서 해당 창을 복원할 근거가 사라진다.
4. **ISSUE-007 · Medium** — 종료 결과 파일이 없거나 읽을 수 없을 때 `--stop`은 0으로 끝나고 `--update`는 복원했다고 보고한다.

5. **ISSUE-009 · Medium** — 상주 감시 중 시작프로그램 상태 조회는 정상 상태를 출력한 뒤 설정 락 때문에 오류로 끝난다.

카카오톡 채팅·계정·설치 파일의 손상이나 유실은 감사 범위에서 확인되지 않았다. 유실 가능성이 확인된 데이터는 **차단기의 창 복원 기록**이다. 업데이트 실패 시에는 백업이 남아도 메인 실행 파일이 일시적으로 빠질 수 있다. 먼저 업데이트 락과 파일 교체 복구를 고치고, 이어 레거시 은닉과 복원 기록을 함께 복구할 수 있도록 보완한다.

## 2. Project Understanding

Windows 10/11 64비트용 포터블 도구다. 기본 모드는 카카오톡 Qt6 하단 광고 영역을 접고 목록 영역을 확장하는 상주 트레이다. 레거시 `--apply`와 `--no-reflow`는 독립 광고 HWND 은닉을 사용한다. 관찰, 복원, 시작프로그램, 업데이트는 별도 명령으로 진입한다.

| 기능 | 입력 → 검증 → 상태 변경 → 결과 |
| --- | --- |
| 트레이 / `--watch` | [main](crates/qt6-app/src/main.rs#L25) → CLI·프로파일 → [WatchSession::begin](crates/qt6-app/src/commands/watch/session/begin.rs#L18)의 인스턴스 가드, 저장된 의도, 대상 탐색·검증 → [run_watch](crates/qt6-app/src/commands/watch/mod.rs#L14)의 WinEvent·주기 라운드 → 트레이 및 로그 |
| 기본 레이아웃 적용 | [run_reflow_step](crates/qt6-app/src/commands/watch/round/reflow_step.rs#L38) → 메인 창·경쟁 프로세스 확인 → [ReflowRuntime](crates/qt6-app/src/reflow/runtime.rs#L66)의 대상·이미지 핀·프로토콜 확인 → C 헬퍼 및 Qt GUI 스레드의 구조·기하 검증과 적용 → 세션이 일치하는 상태 파일 또는 재시도 백오프 |
| 레거시 적용·복원 | [run_apply](crates/qt6-app/src/commands/apply.rs#L8) / [run_legacy_apply_step](crates/qt6-app/src/commands/watch/round/legacy.rs#L14) → 검증·창 스냅샷·변경 게이트 → [Engine::apply](crates/qt6-engine/src/state.rs#L278) → Win32 은닉 및 저널 저장. `--off` / `--restore-and-exit` → 세대 정리 → [restore_all](crates/qt6-engine/src/journal.rs#L332)의 PID·시작 시각·HWND·스탬프·클래스·owner 확인 → 복원 결과와 저널 저장 |
| 종료·재실행 | `--stop` → [stop_running_watcher](crates/qt6-app/src/runtime/instance.rs#L113)의 요청 파일·인스턴스 가드 → [teardown](crates/qt6-app/src/commands/watch/mod.rs#L103)의 저널 복원·헬퍼 정지 → 결과 파일·로그·종료 코드. 다음 상주 실행은 리플로우 상태의 잔재 확인·정리를 시도한다. |
| 시작프로그램 | CLI 또는 트레이 → [startup.rs](crates/qt6-app/src/commands/startup.rs#L74)의 등록·해제 및 상태 확인 → HKCU Run/StartupApproved와 설정 → 다음 로그인에서 트레이 구동. 등록 경로 이동 감지 및 사용자가 비활성화한 항목의 처리 분기가 있다. |
| 업데이트 | CLI 또는 트레이 → [HTTP 조회](crates/qt6-app/src/update/http.rs#L151)와 [매니페스트 검증](crates/qt6-app/src/update/manifest.rs#L32) → 상주 정지·[스테이징](crates/qt6-app/src/update/staging/launch.rs#L43) → [업데이터](crates/qt6-updater/src/install.rs#L43)의 부모 종료 대기, 해시 재검증, 백업·교체 및 선택적 재실행 확인 → 성공 또는 오류·복구 |

`qt6-core`는 모델과 판정, `qt6-win32`는 Windows API 및 FakeWin32, `qt6-engine`은 대상 검증·안전 게이트·저널, `qt6-app`은 CLI·세션·설정·업데이트 조정, `qt6-updater`는 EXE 교체와 복구를 맡는다. `native/reflow`는 기본 레이아웃의 구조 판정과 적용·복원을 수행한다. 빌드와 패키징은 [CI](.github/workflows/ci.yml), [릴리스 워크플로](.github/workflows/release.yml), [Rust 빌드 스크립트](crates/qt6-app/build.rs), [MSVC 빌드 스크립트](scripts/build_native_reflow.ps1)를 참고했다.

데이터는 `%APPDATA%/KakaoTalkQt6AdBlocker/`의 JSON 설정·저널, 요청/결과 파일, 로그 및 리플로우 제어 디렉터리에 저장된다. 설정·저널은 임시 파일을 동기화한 뒤 이름을 바꾸고, 손상된 JSON은 개수 제한이 있는 백업으로 격리한다. 업데이트에는 `%TEMP%` 락·스테이징과 설치 폴더의 이전 EXE 백업이 쓰인다. DB나 DB 마이그레이션은 없다. 외부 의존성은 Win32/Authenticode, 카카오톡 Qt6 런타임, GitHub Releases HTTPS 채널이며, 업데이트는 Ed25519 서명·버전·URL 검증과 크기·SHA-256 대조를 거친다. HTTP에는 연결·수신·시도별 총시간 제한과 일시 오류 재시도가 있다.

## 3. Audit Coverage & Limitations

- [README](README.md), [CLAUDE](CLAUDE.md), [AGENTS](AGENTS.md), [품질 게이트](QT6_QUALITY_GATES.md), 워크스페이스·락파일·툴체인·프로파일·빌드 구성을 확인했다. CodeGraph MCP로 `main → run_watch → teardown → prepare_generation`, `run_stop → stop_running_watcher → clear_exit_result`, `Engine::apply/restore`의 호출자 및 Win32 백엔드 연결, `prepare_update / launch_helper → update_executable_with → recover_interrupted_swap` 구간을 조사했다. 후자의 프로세스 경계는 명령 인자와 헬퍼 진입점을 대조해 이어 붙였다.
- CodeGraph 결과의 소스 생략 구간, OS 콜백, C/Rust 경계, 조건부 컴파일, 스크립트와 파일 IPC는 직접 확인했다. 그래프의 심볼 동명 후보와 실험용 스크립트 참조를 릴리스 경로의 근거에서 제외했다. 정적 근거로 실패 분기를 확정한 항목도 실제 환경의 발생 빈도는 알 수 없다.
- Windows x64 호스트(빌드 26300), Rust/Cargo 1.100.1에서 테스트 프로세스의 `TEMP`, `TMP`, `APPDATA`를 격리했다. 실제 차단기 프로세스가 실행 중이었으며 종료하거나 설정을 바꾸지 않았다. CLI 스모크는 자체 점검, 시작프로그램 조회(HKCU 조회 및 격리된 설정 경로), 격리된 중지 요청을 포함한다.
- `cargo test --workspace`는 첫 테스트 바이너리에서 59건 통과, 2건 실패로 종료 코드 101을 반환했다. `settings::tests::concurrent_field_updates_preserve_both_choices`와 `settings::tests::separate_process_field_updates_are_serialized`가 `configuration is busy`로 실패했다. 테스트 파일 경로와 달리 설정 뮤텍스 이름은 실행 중인 제품과 공유된다.
- 추가로 `cargo test --workspace --no-fail-fast`를 실행했다. 248건 통과, 7건 실패(종료 코드 101)였다. 위 설정 테스트 2건과 별도로 트레이 차단 의도 저장 3건, `startup_status_reports_registry_state`, `stop_without_running_watcher_reports_and_leaves_no_request`가 실패했다. 트레이 테스트는 동일 설정 저장 경로를 호출한다. 중지 스모크의 사전 확인은 로컬 뮤텍스만 조회했고, 실패 뒤 격리 경로에 중지 요청 파일 1개가 남았다. `--startup-status`를 격리된 경로에서 별도로 실행해 상태 출력과 함께 설정 락 오류 및 종료 코드 5를 확인했다 (ISSUE-009).
- `cargo fmt --all -- --check` 및 `cargo clippy --workspace --all-targets -- -D warnings`는 종료 코드 0. 빌드는 업데이터 내장용 스테이징 파일이 없다는 경고를 냈다. `cargo test -p qt6-app --example sign_update`는 4건 통과했다.
- 실제 카카오톡의 광고 노출·적용·복원, Windows 10 실기, 로그오프·종료·멀티 세션 실측, 로그인 후 실제 자동 시작, MSVC 네이티브 재빌드 및 독립 실행 `--protocol-version` / `--test-gates`, 배포 ZIP과 운영 GitHub 업데이트는 **NOT_RUN**이다. 테스트 픽스처에서 확인한 결과에 실기 `SUPPORTED_SPOT`이나 제품 `PASS`를 부여하지 않았다. Linux/macOS는 제품 지원 범위 밖이며 변경 명령의 플랫폼 가드는 소스로 확인했다.

## 4. High-Risk Issues

### [ISSUE-005] 레거시 은닉 직후 중단되면 복원 저널이 남지 않는다

- **위치** — [Engine::apply](crates/qt6-engine/src/state.rs#L323), [run_apply](crates/qt6-app/src/commands/apply.rs#L103), [run_legacy_apply_step](crates/qt6-app/src/commands/watch/round/legacy.rs#L37)
- **우선순위 · 신뢰도** — Medium · Confirmed (코드 흐름)
- **문제·발생 조건** — 유효한 독립 광고 HWND를 처음 숨길 때 `hide_window`가 먼저 실행되고 그 다음 메모리 저널이 갱신된다. 호출자가 디스크에 저장하기 전 차단기만 비정상 종료되면, 같은 카카오톡 프로세스에 숨은 창이 남아도 새 저널 항목은 없다.
- **영향·근거** — 후속 적용은 이미 숨겨진 창을 건너뛰고, 복원은 저널 소유분만 순회한다. 이 조건에서는 `--off`로 해당 창을 되돌릴 수 없으며 카카오톡 자체가 창을 재생성하거나 프로세스를 재시작해야 원상태로 돌아갈 수 있다.
- **반증 확인** — 뮤텍스, 세대 격리, 스탬프와 원자 저장은 각각 경쟁 실행, 잘못된 창 복원, 부분 파일을 막는다. 은닉과 저장 사이의 프로세스 중단은 처리하지 못한다. 두 호출자 모두 저널 저장 오류가 반환되면 롤백을 시도하나 프로세스가 먼저 종료되면 실행되지 않는다. 기본 네이티브 레이아웃에는 별도 복원 경로가 있다.
- **호출·영향 범위** — CodeGraph에서 단발 및 레거시 상주 호출자 → `Engine::apply`, `Engine::restore → restore_all`을 확인했다. 파일 저장은 각 앱 호출자가 담당한다.
- **권장 수정 방향·회귀 테스트** — 앞선 소유권과 가시성 증거를 복구 가능한 형태로 영속화한 뒤 변경하고, 다음 실행은 적용 전후 상태를 스탬프와 함께 대조한다. FakeWin32에서 의도 저장 직후, 은닉 직후, 커밋 직후를 각각 중단시켜 기존에 보였던 동일 창만 복원되며, 스탬프가 달라진 창과 원래 숨겨진 창에는 호출이 없음을 확인한다.

### [ISSUE-006] 업데이트 락이 획득 경쟁과 업데이터 인계를 보호하지 못한다

- **위치** — [acquire_update_lock / UpdateLock](crates/qt6-app/src/update/staging/lock.rs#L71), [prepare_update / launch_helper](crates/qt6-app/src/update/staging/launch.rs#L43), [업데이터 main](crates/qt6-updater/src/main.rs#L150)
- **우선순위 · 신뢰도** — High · Confirmed (코드 흐름과 경쟁 순서)
- **문제·발생 조건** — 락 파일이 없다고 판단한 두 호출자가 겹치면, 뒤 호출자의 무조건 `remove_file`이 앞 호출자가 이미 `create_new`로 만든 락까지 지울 수 있다. 정상 인계에서도 파일에는 스테이징을 시작한 부모 PID가 계속 남는다. 업데이터가 작업하는 동안 부모가 종료되면, 새 호출자는 살아 있는 업데이터의 락을 고아 락으로 판단할 수 있다.
- **영향·근거** — 획득자가 둘이 되거나 업데이터 실행 중 락이 재획득돼 같은 설치 경로의 백업·교체·재실행 확인이 겹칠 수 있다. 스테이징 가드와 업데이터 모두 파일 경로 기준으로 정리하므로 앞 작업이 나중 작업의 락을 지울 수 있다. 실제 동시 교체는 실행하지 않았다.
- **반증 확인** — `create_new`는 파일이 남아 있을 때만 배타적이다. 프로세스 내부 단일 비행은 독립 프로세스에 적용되지 않는다. 앱의 인스턴스 가드는 부모와 함께 풀리며, 업데이터 쪽 인계는 락 경로 전달이다. 서명·해시 대조는 각 다운로드를 검증하며 두 교체의 순서는 보장하지 않는다.
- **호출·영향 범위** — CodeGraph에서 `acquire_update_lock`의 스테이징 호출자와 `update_executable_with`의 업데이터 진입점을 확인했다. `lock.leak()`, 자식 인자, 새 프로세스의 삭제 분기로 연결을 검증했다.
- **권장 수정 방향·회귀 테스트** — 설치 경로별 배타성을 업데이터의 교체·복구 종료까지 유지하는 소유권 인계를 정의한다. 독립 프로세스 두 개를 각각 새 락 생성 직전과 부모 종료 직후에 경합시키고, 업데이터 완료 전 두 번째 진입이 거부되며 락 정리는 현재 소유자만 수행하는지 검증한다.

### [ISSUE-007] 복원 결과가 없을 때 종료와 복원 확인이 섞인다

- **위치** — [teardown](crates/qt6-app/src/commands/watch/mod.rs#L122), [last_exit_restored](crates/qt6-app/src/runtime/instance.rs#L141), [run_stop](crates/qt6-app/src/commands/stop.rs#L15), [acquire_instance_for_update](crates/qt6-app/src/commands/update_cmd.rs#L150)
- **우선순위 · 신뢰도** — Medium · Confirmed (코드 흐름)
- **문제·발생 조건** — 감시기가 종료돼 인스턴스 가드가 풀렸지만 파일 기록 전 중단, 결과 파일 쓰기 오류 또는 읽기·파싱 오류가 나면 결과는 `None`이다. `--stop`은 기록 없음 문구를 출력하고 0으로 종료한다. `--update`는 `Some(false)`만 경고하므로 `None`에서 복원했다고 출력한다.
- **영향·근거** — 자동화가 종료 코드 0을 복원 성공으로 처리할 수 있고, 업데이트 사용자는 확인되지 않은 복원을 완료로 안내받는다. 강제 종료 경로에도 조기 결과 기록이 없어 리플로우 대기 중 중단 시 이 상태가 생길 수 있다.
- **반증 확인** — 가드 해제는 감시기 종료만 증명한다. 리플로우의 완료 상태 확인과 복원 실패 보고는 최종 결과 파일이 정상 기록돼 읽힌 경우에는 동작한다. `teardown`은 저널을 먼저 저장하지만 최종 결과 파일은 리플로우 대기 뒤에 쓰고 쓰기 오류는 무시한다. 다음 실행의 잔재 확인으로 이전 CLI 결과를 정정할 수 없다.
- **호출·영향 범위** — CodeGraph의 `run_stop → stop_running_watcher → clear_exit_result`와 `last_exit_restored`의 두 호출자 확인 후, 파일을 쓰는 `teardown`과 읽는 `exit_report`를 대조했다.
- **권장 수정 방향·회귀 테스트** — 요청별 식별자와 잠정 미확인·최종 확인 상태를 기록하고, 결과 없음도 미확인으로 전달한다. 임시 경로에서 결과 없음·잘린 파일·쓰기 실패·정상 완료를 주입하고, `--stop`의 미확인 코드 5 및 `--update`의 정확한 안내를 검증한다.

### [ISSUE-008] 업데이트 두 번째 이동 실패 후 자동으로 이전 EXE를 되돌리지 못한다

- **위치** — [PreparedInstall::commit](crates/qt6-updater/src/transaction.rs#L157), [update_executable_with](crates/qt6-updater/src/install.rs#L96), [relaunch_previous](crates/qt6-updater/src/process.rs#L109)
- **우선순위 · 신뢰도** — High · Confirmed (코드 흐름)
- **문제·발생 조건** — 기존 EXE를 백업으로 옮긴 뒤 새 EXE를 기본 경로로 옮기는 동작이 재시도 후에도 실패하면 바로 오류를 반환한다. 두 동작 사이에 업데이터가 비정상 종료되는 경우에도 기본 경로는 비어 있다.
- **영향·근거** — 이전 버전 재실행은 기본 경로가 파일일 때만 진행한다. 그래서 해당 파일을 가리키는 바로가기·로그인 등록·CLI가 함께 동작하지 않는다. 기존 바이트는 보통 백업에 남고, 배포 ZIP의 옆 폴더 `qt6-updater.exe`를 통한 수동 복구 경로는 있다.
- **반증 확인** — 준비 파일은 같은 디렉터리에 복사·동기화하고 해시를 확인하며, 이동은 잠금 관련 오류를 재시도한다. 이 보호는 두 이동을 한 번에 커밋하지 않는다. 새 프로세스 준비 실패에 대한 롤백은 교체 성공 이후에만 실행된다. `recover_interrupted_swap`은 다음 업데이터 설치 작업의 앞부분에 있지만 사용자가 기본 EXE를 더블클릭할 때 업데이터를 호출하는 진입점은 없다.
- **호출·영향 범위** — CodeGraph의 `update_executable_with`, `PreparedInstall`, `recover_interrupted_swap`, `relaunch_previous` 연결과 업데이터 실패 분기를 확인했다. CLI·트레이가 같은 교체 경로를 사용한다.
- **권장 수정 방향·회귀 테스트** — 가능한 경우 OS 교체 원시 연산으로 기본 경로 공백을 제거하고, 실패가 반환되는 경로에는 백업 즉시 복구와 재실행을 연결한다. 비정상 종료를 처리할 독립 복구 진입점도 배포 방식에 맞게 검증한다. 임시 설치본의 두 번째 이동에 실패를 주입해 기본 경로에 이전 바이트가 돌아오는지 확인하고, 별도 프로세스 중단 케이스에서도 복구 후 기본 경로가 다시 실행되는지 확인한다.

### [ISSUE-009] 상주 실행 중 시작프로그램 상태 조회가 오류로 끝난다

- **위치** — [run_startup](crates/qt6-app/src/commands/startup.rs#L204), [AppSettings::update](crates/qt6-app/src/settings.rs#L79), [WatchSession::begin](crates/qt6-app/src/commands/watch/session/begin.rs#L18)
- **우선순위 · 신뢰도** — Medium · Confirmed (격리 경로 CLI 실행)
- **문제·발생 조건** — `--startup-status`는 레지스트리 상태를 출력하고 설정 파일의 사본도 갱신하려 한다. 상주 감시기가 설정 뮤텍스를 실행 내내 점유하는 경우 별도 CLI 프로세스의 갱신은 실패한다.
- **영향·근거** — 상주 감시기가 실행된 상태에서 임시 `APPDATA`로 명령을 실행했다. 시작프로그램 상태는 출력됐고, 설정 락 오류 뒤 종료 코드 5가 반환됐다. 자동화에서는 유효한 조회가 실패로 처리된다.
- **반증 확인** — 레지스트리 조회 자체는 성공한다. 원자 저장과 설정 트랜잭션은 경쟁 쓰기를 막지만 조회 성공 여부를 설정 쓰기 결과와 분리하지 않는다. 트레이의 상태 조회 함수는 이 CLI 분기를 거치지 않는다.
- **호출·영향 범위** — CodeGraph에서 `run_startup → AppSettings::update → ConfigMutex::acquire_cross_session`을 확인했다. 상주 시작 코드의 락 수명과 비교했다. 문제가 관찰된 진입점은 별도 `--startup-status` 프로세스다.
- **권장 수정 방향·회귀 테스트** — 조회 명령은 레지스트리에서 읽은 상태를 반환하고, 설정 사본 동기화는 등록·해제 또는 상주 갱신 경로에서 처리한다. 테스트 전용 뮤텍스가 점유된 상태에서도 조회 결과와 종료 코드 0이 나오고 파일은 바뀌지 않아야 한다.

## 5. Potential Functional Gaps

- **Confirmed Gap — 테스트의 제품 뮤텍스 의존성.** 임시 경로를 쓰는 설정 동시성 테스트도 제품의 `ConfigMutex::acquire_cross_session`을 호출한다. 실행 중인 차단기와 분리되지 않아 감사 환경에서 실패했다. 중지 스모크는 `Local` 범위의 `InstanceMutex::acquire`로 실행 여부를 판정하지만 제품은 `Global` 우선이다. 테스트용 이름을 부모·자식 모두에 전달할 수 있으면 제품 실행 여부와 무관하게 경합과 중지 동작을 확인할 수 있다. [설정 테스트](crates/qt6-app/src/settings.rs#L150) · [중지 스모크](crates/qt6-app/tests/profile_cli.rs#L24)
- **Confirmed Gap — 진단 출력의 경로 정제.** 창 제목에는 기본 마스킹이 있지만 레거시 적용 JSON은 `journal`에 전체 경로를 넣고 `--stop` 실패 문구는 로그 경로를 표시한다. 로컬 출력이 공유 지원 자료로 복사될 때 사용자 디렉터리를 포함할 수 있다. 진단 출력에 경로가 필요하면 파일명이나 정제된 상대 경로를 사용하도록 계약을 정하는 편이 적절하다. [적용 JSON](crates/qt6-app/src/commands/apply.rs#L119) · [종료 안내](crates/qt6-app/src/commands/stop.rs#L19)
- **Likely Gap — OS 종료 전체 시간 예산 검증.** 현재 테스트는 4초 선택을 검증한다. 이벤트 수신, 트레이 콜백, 기존 작업 종료, 저널 복원, 헬퍼 대기, 결과 기록까지 합친 시간의 증거가 없다. 문서에 고지된 강제 종료 제한을 재분류하지 않았다. [제어 처리기와 테스트](crates/qt6-app/src/runtime/suspend.rs#L27) · [세션 종료 콜백](crates/qt6-app/src/commands/watch/session/policy.rs#L64)

## 6. Documentation Mismatches

- README의 `--stop` 설명은 복원 미확인 시 5를 약속한다. 감시기가 종료됐으나 결과 파일이 없는 분기는 0을 반환한다. ISSUE-007 참조. [README](README.md#L197) · [run_stop](crates/qt6-app/src/commands/stop.rs#L19)
- CLAUDE의 런타임 메모는 강제 종료 시 결과 파일을 먼저 남긴다고 설명한다. 실제로 먼저 처리하는 것은 레거시 저널이며, 종료 결과 파일은 리플로우 대기 뒤 기록한다. [CLAUDE](CLAUDE.md#L50) · [teardown](crates/qt6-app/src/commands/watch/mod.rs#L122)
- CLAUDE의 안전 게이트 불변조건은 레거시 HWND 변경에 적용된다. 기본 리플로우에는 Rust의 대상 검증과 네이티브의 구조·기하·복원 검증이 별도로 있다. 같은 문단의 저널 정리 규칙도 생명주기 `release_target`이 `prune_dead_entries`를 직접 호출하는 현재 구현과 차이가 있다. 직접 호출로 인한 별도의 기능 고장은 확인되지 않았다. [CLAUDE](CLAUDE.md#L39) · [레이아웃 호출](crates/qt6-app/src/commands/watch/round/reflow_step.rs#L50) · [release_target](crates/qt6-app/src/commands/watch/session/lifecycle.rs#L193)
- AGENTS의 경로 PII 제한과 일부 CLI·오류 출력 간 차이가 있다. §5의 진단 출력 항목 참조. README의 최신 카카오톡 호환성·성능 실측 문구는 이번 감사로 새로 검증하지 않았다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

1. ISSUE-006의 락 소유권을 업데이터까지 연결해 교체·복구에 동시에 진입하지 못하도록 한다.
2. ISSUE-008의 교체 실패 시 기본 실행 경로를 즉시 복구한다. 업데이터 자체 중단 시에도 접근할 수 있는 복구 진입점을 검증한다.
3. ISSUE-005의 레거시 은닉을 복원 가능한 영속 기록과 연결한다. 기존 세대·스탬프 검사는 유지한다.

### Phase 2 — Stability

1. ISSUE-007의 복원 확인 결과를 요청별로 전달하고, 강제 종료 경로에 잠정 결과와 전체 시간 예산을 적용한다. README와 CLAUDE를 실제 코드 및 결과에 맞춘다.
2. ISSUE-009의 조회를 설정 쓰기와 분리한다. 설정·중지 테스트가 양쪽 프로세스에서 동일한 테스트 전용 뮤텍스를 사용하도록 하고, 진단 출력의 경로 정제를 검증한다.

### Phase 3 — Structural

1. 파일 교체·저널·종료 IPC에 실패를 주입할 수 있는 경계를 마련해 프로덕션과 같은 호출 경로에서 테스트한다.
2. 합성 Win32/Qt 픽스처와 통제된 실기 증거를 품질 게이트의 상태로 별도 기록한다. 운영 릴리스는 서명된 스테이징 산출물과 호환 업데이터를 사용하는 패키징 검증을 이어간다.

## 8. Test Recommendations

| 유형 | 입력과 기대 결과 |
| --- | --- |
| Unit | 종료 결과 파일 없음·빈 파일·잘린 값·성공 값으로 판정한다. 현재 요청에 대응하는 정상 성공 값만 복원 확인으로 보고한다 (ISSUE-007). |
| Integration | 임시 디렉터리와 FakeWin32에서 동일 PID·시작 시각·창 스탬프를 유지한 채 은닉 직후 차단기를 재시작한다. 해당 창을 복원하고 다른 세대 및 원래 숨겨진 창은 그대로 유지한다 (ISSUE-005). |
| End-to-End | 폐쇄형 Windows Qt 픽스처에 광고와 일반 패널을 동시에 표시한다. 트레이 ON → 목록 확장 확인 → OFF/종료 → 원래 기하 확인 → 재시작 → 의도 재적용을 검증한다. 미검증 구조에서는 두 패널 모두 유지돼야 한다. |
| Concurrency | 동일 임시 설치 경로에서 독립 프로세스 두 개가 같은 시점에 락을 요청하고 첫 부모 종료 후에도 다시 경합한다. 정상 소유권 인계 동안 교체는 한 건만 실행되고 뒤 작업의 락을 앞 작업이 제거하지 못한다 (ISSUE-006). |
| Regression | 두 번째 파일 이동 실패, 이동 사이 프로세스 중단, 새 버전 준비 신호 없음 세 조건을 구분한다. 각 경로의 복구 시점에 이전 EXE가 정상 기본 경로에 존재하고 다음 실행이 가능해야 한다 (ISSUE-008). |
| Platform-specific | Windows 10/11 x64 VM에서 콘솔 닫기·로그오프·셸 재시작, 동일 사용자 멀티 세션과 다른 사용자 세션, 한글·공백 경로를 검증한다. 제한 시간 안의 결과는 실제 복원 판정과 일치하고, 권한·잠금 실패는 명시적으로 보고하며, 다른 세션의 상태 파일을 오인하지 않아야 한다. |
| Network / Integration | 로컬 서버가 503 뒤 성공, 404, 본문 중간 종료, 잘못된 크기·해시를 반환한다. 일시 오류만 유한 재시도하고 미검증 파일은 설치하지 않으며, 기존 설치를 유지한다. |

## 9. Final Assessment

| 항목 | 평가 | 근거 |
| --- | --- | --- |
| Functional Correctness | Needs Work | 기본 실행에 검증과 폴백이 있으나 종료 결과와 업데이트 복구에서 사용자 계약이 어긋난다. |
| Runtime Stability | Needs Work | 기본 경로의 가드와 백오프를 확인했다. 독립 업데이터의 동시 실행과 교체 중단에 취약하다. |
| Data Integrity | Needs Work | JSON 저장에는 무결성 보호가 있다. 레거시 은닉의 복원 근거와 업데이트 기본 경로는 중단 시 유실될 수 있다. |
| Error Resilience | Needs Work | 네트워크 재시도, 복원 펜스, 수동 복구가 있다. 두 번째 이동 실패 후 자동 복구와 미확인 결과 전달이 부족하다. |
| Cross-platform Robustness | Acceptable | Windows 전용 범위와 비지원 경로의 가드가 명시돼 있다. Windows 10/11 빌드·세션 행렬의 실기 동작은 미검증이다. |
| Test Confidence | Needs Work | 포맷·Clippy 및 서명 예제는 통과했다. 워크스페이스 테스트 7건이 설정 저장·상태 조회·중지 경로에서 실패했고, 실제 Qt 광고 E2E는 미실행이다. |

실제로 먼저 수정할 세 문제는 **업데이트 락 획득·인계(ISSUE-006)**, **교체 실패 시 기본 EXE 복구(ISSUE-008)**, **강제 중단에 견디는 레거시 복원 기록(ISSUE-005)**이다.

## 10. Remediation Status

| 이전 이슈 | 현재 리비전에서 재확인한 상태 |
| --- | --- |
| ISSUE-001 | 조치 유지. 단발 적용이 `prepare_generation`을 호출하고 저널 식별 키에 시작 시각이 포함된다. ISSUE-005는 동일 세대에서 은닉과 저널 저장 사이에 생기는 별도 결함이다. |
| ISSUE-002 | 부분 조치. 레거시 복원·저장 우선 및 강제 종료 4초 제한은 적용됐다. 최종 결과 조기 기록은 구현에서 확인되지 않았다 (ISSUE-007). |
| ISSUE-003 | 완화 유지. 인스턴스와 설정 모두 `Global` 우선 및 `Local` 폴백을 사용한다. 폴백 시 보호는 세션 범위이며 공유 파일 경로는 그대로다. 실제 다중 세션은 NOT_RUN이다. |
| ISSUE-004 | 부분 조치. 죽은 PID의 락을 즉시 회수하는 코드가 있다. 업데이터 인계 뒤 부모 PID가 죽었을 때의 판단과 기존 락 회수 경쟁은 ISSUE-006에 기록했다. |

§1~9는 기준 리비전의 감사 결과다. 아래는 후속 작업 트리의 조치 상태다.

| 후속 이슈 | 조치 및 확인 범위 |
| --- | --- |
| ISSUE-005 | 수정. 적용 게이트를 통과한 창은 스탬프와 원래 가시 상태를 디스크에 기록한 뒤 은닉한다. 저장 실패 시 새 은닉을 취소한다. FakeWin32로 은닉 전·후의 복원과 재사용 HWND의 거부를 확인했다. |
| ISSUE-006 | 수정. 설치 경로별 배타 파일 핸들을 스테이징부터 업데이터 종료까지 유지한다. Windows의 경쟁 획득, 부모 핸들 해제 후 자식의 락 유지, 다른 설치 경로의 동시 처리, 실제 업데이터 CLI 인계를 격리 환경에서 검증했다. 해석이 달라진 인계 때문에 업데이터 프로토콜을 2로 올렸다. |
| ISSUE-007 | 수정. 상주 종료 시 잠정 미확인과 최종 결과를 각각 기록한다. 중지 요청 ID가 일치하는 완료 결과만 성공으로 처리한다. 파일 누락·잘린 내용·다른 요청과 OS 종료 대기 시간 예산을 테스트했다. 실제 Windows 종료·로그오프는 NOT_RUN이다. |
| ISSUE-008 | 반환 가능한 교체 실패는 수정. 검증 가능한 백업을 먼저 만들고 단일 이동을 우선한다. Windows 실행 이미지 잠금 때문에 두 번의 이동이 필요하면 두 번째 이동 실패 시 즉시 원래 EXE로 복구한다. 이전 이미지가 실제 실행 중인 픽스처와 실패 주입을 통과했다. 두 이동 사이 업데이터를 강제 종료하면 기본 경로가 비는 예외는 남아 있으며, 인접한 독립 업데이터의 `--recover`로 복구하는 경로를 CLI 픽스처에서 확인했다. |
| ISSUE-009 | 수정. `--startup-status`는 레지스트리에서 상태를 읽고 설정 파일을 변경하지 않는다. 상주 차단기가 계속 실행 중인 호스트에서 임시 앱 데이터로 CLI를 검증했다. |

설정·중지 회귀 테스트는 제품과 분리된 뮤텍스 이름을 쓴다. 대상에서 확인한 CLI 진단은 전체 저널·로그 경로 대신 파일명 또는 안내를 반환한다. 다운로드 응답이 중간에 끊기면 부분 파일을 제거하며 로컬 HTTP 픽스처로 확인했다.

후속 검증에서는 `cargo test --workspace` 260건 통과, `cargo fmt --all -- --check`와 `cargo clippy --workspace --all-targets -- -D warnings` 통과를 확인했다. 서명 예제 4건, 릴리스 사전 검증 픽스처, 본체·업데이터의 잠금된 릴리스 빌드도 통과했다. 업데이터 프로토콜은 `qt6-adblocker-updater-protocol-2`였다. MSVC 네이티브 빌드, `qt6-reflow/3` 확인, `--test-gates`와 네이티브 자가 테스트도 통과했다.

실제 카카오톡 광고 적용·복원, Windows 10과 멀티 세션, 강제 종료 실기, 서명된 운영 릴리스는 **NOT_RUN**이다. 네이티브 빌드와 자체 픽스처는 실기 지원 판정에 포함하지 않는다.

## 11. Follow-up Audit — 트레이 제어·시작프로그램·대상 재탐색

기준은 §10의 후속 변경이 반영된 `main` 작업 트리다. CodeGraph로 `run_watch → process_menu → dispatch_menu`, `heal_login_startup_if_wanted → register_login_startup`, `refresh_target_on_restart → discover_target_pid`를 추적하고 Win32 호출 및 기존 테스트로 분기를 확인했다.

| 이슈 | 우선순위 · 신뢰도 | 재현 조건과 반증 확인 | 수정 방향 |
| --- | --- | --- | --- |
| ISSUE-010 | Medium · Confirmed | `--no-reflow`로 HWND를 숨긴 후 트레이에서 차단을 끄면 헬퍼만 멈추고 저널은 그대로 남았다. 관찰 라운드는 변경을 수행하지 않으며 실제 HWND 복원은 별도 수동 메뉴나 종료에서만 실행됐다. 수동 복원도 개별 창 실패나 저널 저장 실패를 성공 문구에 반영하지 않았다. | 두 메뉴가 공통 복원 경로를 사용하고, 레이아웃·창·저널 결과를 함께 판정한다. |
| ISSUE-011 | Medium · Confirmed | 차단을 끈 상태에서 `--register-startup`을 실행하면 일반 등록도 `blocking_enabled=true`를 먼저 저장했다. 등록 실패 전에 의도가 바뀔 수 있었으며, 반대로 트레이와 해제 경로는 설정 락을 확보하기 전에 레지스트리를 변경했다. 설정 파일의 원자 저장은 이 순서에 영향을 주지 않았다. | 일반 등록은 차단 의도를 유지하고 `--shadow`의 명시적 요청만 반영한다. 설정 트랜잭션을 얻은 뒤 레지스트리를 변경한다. |
| ISSUE-012 | Medium · Confirmed | 최초 생성 시각 조회가 0을 반환했다가 다음 라운드에 정상화되면 `refresh_target_on_restart`가 동일 세대로 보고 반환했다. `Engine::apply`의 영속 저널 가드는 생성 시각 0에서 변경을 안전하게 거부하지만, 세션은 다시 확인한 시각을 저장할 기회를 잃었다. | 알려진 동일 세대만 유지하고 미확인→확인 전이를 재식별한다. |
| ISSUE-013 | Medium · Confirmed | 드리프트나 레거시 재등장 회로로 중단된 상태에서 `지금 광고 적용`을 누르면 최신 검증을 시도하기 전에 반환했다. 자동 검증은 다음 주기에 실행되며 재등장 회로의 명시적 초기화는 이 메뉴 승인 분기에 있었다. | 사용자가 재적용을 요청하면 전체 검증을 다시 실행한다. 통과할 때만 중단 상태와 재등장 회로를 초기화한다. |
| ISSUE-014 | Low · Confirmed | 레거시 자동 시작 마이그레이션은 따옴표로 묶인 EXE 경로 전체에 공백 분리를 적용했다. 폴더명에 독립된 `--shadow` 토큰이 있으면 일반 등록을 관찰 모드 등록으로 오인할 수 있었다. 이후 EXE 경로 일치 검사는 실제 같은 경로이므로 이를 막지 못했다. | 자동 생성했던 두 인자 형태를 경로와 분리해서 인식한다. |
| ISSUE-015 | Medium · Confirmed | `Run` 값 삭제가 실패해도 기존 승인 표식 삭제를 시도했다. 두 레지스트리 값에 서로 다른 권한이 적용된 경우, 남아 있는 등록에서 사용 중지 표식이 없어질 수 있었다. 또한 승인 키 열기의 실제 오류를 모두 키 없음으로 처리해 등록 성공을 보고했다. | `Run` 값이 제거된 경우에만 승인 표식을 정리하고, 승인 키를 열 수 없는 오류는 호출자에 전달한다. |

### 조치 및 회귀 검증

- **ISSUE-010** 수정. 차단 끄기와 수동 복원이 같은 `Engine::restore` 경로를 사용한다. FakeWin32에서 소유한 창 1개만 복원되고, 같은 PID의 미소유 창은 숨겨진 상태를 유지했다. 저널 저장 실패와 이미 종료된 헬퍼의 미복원 상태도 성공으로 표시하지 않는지 확인했다. [트레이 복원](crates/qt6-app/src/commands/watch/round/menu.rs#L126) · [트레이 회귀 테스트](crates/qt6-app/src/commands/watch/round/tests.rs)
- **ISSUE-011·014** 수정. 일반 등록은 기존 의도를 유지하고 명시적 `--shadow`만 저장한다. 락 실패 시 레지스트리 콜백이 호출되지 않고, 등록 콜백 실패 시 새 설정을 저장하지 않는다. 따옴표 경로와 인자 값 안의 `--shadow`를 마이그레이션 대상에서 제외했다. [시작프로그램 명령](crates/qt6-app/src/commands/startup.rs) · [설정 트랜잭션](crates/qt6-app/src/settings.rs)
- **ISSUE-012·013** 수정. 대상의 알려진 동일 생성 시각에서만 재식별을 생략한다. 명시적 재적용은 실패 시 중단 상태를 유지하고, 전체 검증에 성공하면 다시 적용할 수 있다. 0에서 유효한 생성 시각으로 바뀌는 조건과 검증 실패→성공 순서를 회귀 테스트로 고정했다. [재탐색](crates/qt6-app/src/commands/watch/session/lifecycle.rs) · [명시적 재적용](crates/qt6-app/src/commands/watch/round/plan.rs)
- **ISSUE-015** 수정. Win32 삭제 결과를 주입해 접근 거부 시 승인 표식을 그대로 두는지 검증했다. 승인 키가 없는 경우에는 `Run` 값으로 등록할 수 있으며, 다른 열기 오류는 등록 실패로 보고한다. [Win32 등록·해제](crates/qt6-win32/src/startup.rs)

이번 범위에서 채팅·계정 데이터에 쓰는 경로는 확인되지 않았다. 직접 확인한 것은 Windows 호스트의 격리 설정·저널, FakeWin32, 레지스트리 변경 콜백 및 Win32 반환값 분기다. 실제 사용자 HKCU 등록·해제, Explorer 로그인, 대상 프로세스 재시작, 카카오톡 화면 동작은 **NOT_RUN**이다. HKCU 값과 설정 파일은 별도 저장소다. 한쪽 쓰기가 성공한 뒤 다른 쪽이 실패하거나 프로세스가 중단될 때 이전 상태로 함께 되돌리는 동작은 이번 범위에서 구현하지 않았다.

`cargo test --workspace` 268건 통과, `cargo fmt --all -- --check` 및 `cargo clippy --workspace --all-targets -- -D warnings` 통과를 확인했다. `qt6-updater`와 `qt6-app`의 `--release --locked` 빌드도 통과했다.
