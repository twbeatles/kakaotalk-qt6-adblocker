# Project Audit

2026-12-02 KST · Windows x64 · workspace 0.1.12 · 기준 리비전 `f4953fa`

## 1. Executive Summary

**전체 위험도 High.** 기본 리플로우, 레거시 HWND 경로와 자체 업데이트에는 대상 검증, 복원 소유권 확인, 백업 및 잠금이 구현돼 있다. 현재 남은 위험은 상태 변경 직전·직후에 프로세스가 중단되거나 저장소 읽기가 실패할 때 복구에 필요한 정보가 사라지거나 종료 결과가 성공으로 기록된다는 점이다.

| 먼저 볼 문제 | 사용자 영향 |
| --- | --- |
| [ISSUE-016](#issue-016-읽을-수-없는-복원-저널을-빈-저널로-덮어쓴다) | 읽기 오류 뒤 복원 증거를 덮어써 기존 숨김을 풀지 못할 수 있다. |
| [ISSUE-017](#issue-017-네이티브-리플로우가-복구-흔적보다-먼저-화면을-변경한다) | 초기 적용 중 헬퍼가 중단되면 변경된 화면이 남고 다음 실행에서 잔재를 놓칠 수 있다. |
| [ISSUE-018](#issue-018-상주-종료가-이미-알려진-리플로우-미복원을-성공으로-보고한다) | 트레이 종료와 `--stop`이 미복원 상태에서도 성공을 보고할 수 있다. |
| [ISSUE-020](#issue-020-시작프로그램-등록과-사용자-설정이-부분-성공한다) | 해제 실패 뒤 다음 실행에서 자동 등록이 되살아나거나, 관찰 모드 등록이 차단 모드로 동작할 수 있다. |
| [ISSUE-022](#issue-022-교체-후-준비-확인-전에-업데이터가-중단되면-롤백을-재개하지-않는다) | 새 EXE의 정상 기동이 확인되기 전에 중단되면 다음 실행에서 교체를 미완료로 판단할 근거가 없다. |

데이터 유실 가능성은 **도구가 소유한 복원 저널, 설정 및 설치 상태**에서 확인했다. 대상 앱의 채팅·계정 데이터를 저장하거나 변경하는 사용자 기능은 검토한 경로에서 발견하지 않았다. 우선 순위는 복원 저널의 읽기 오류 보존, 네이티브 변경 전 복구 상태 기록, 종료 시 미복원 상태 전파 순이다.

## 2. Project Understanding

Windows 10/11 x64에서 `KakaoTalkUI.exe`의 하단 광고 영역을 정리하는 포터블 도구다. 기본 경로는 QML Loader 가시성을 바꿔 채팅 목록을 확장한다. `--apply` 단발 및 `--no-reflow` 상주는 확인된 HWND를 숨기는 레거시 경로를 사용한다.

- `qt6-app`은 CLI, 트레이, 대상 검증, 설정·중지 신호 및 업데이트 요청을 담당한다. `qt6-core`는 프로파일·정책 모델, `qt6-engine`은 적용 게이트·복원 저널, `qt6-win32`는 창·프로세스·서명·레지스트리·뮤텍스를 맡는다. `qt6-updater`는 설치 트랜잭션과 재실행을 담당한다. `native/reflow`는 C 헬퍼와 Qt 대상에서 동작하는 페이로드를 제공한다.
- 로컬 상태는 `%APPDATA%/KakaoTalkQt6AdBlocker/` 아래의 `qt6_settings.json`, `restore_journal.json`, 로그, 중지·결과 파일과 리플로우 상태다. 자동 시작은 HKCU `Run`과 `StartupApproved`를 사용한다. 설치 폴더에는 업데이트 잠금·백업·해시 사이드카가 생긴다. DB, SQL, DB 마이그레이션과 서버 측 캐시는 해당 제품 경로에 없다.
- 런타임 외부 의존성은 Win32/Authenticode, 대상 Qt6 DLL과 QML 구조, GitHub Releases다. Rust 의존성의 대표 경계는 `clap`, `serde_json`, `windows`, `ureq`, `sha2`, `ed25519-dalek`이다. 빌드·패키징은 Cargo, MSVC 및 GitHub Actions를 사용한다. [빌드 설정](Cargo.toml) · [툴체인](rust-toolchain.toml) · [CI](.github/workflows/ci.yml) · [릴리스 절차](docs/RELEASE.md)

| 사용자 흐름 | 실행 경로와 결과 |
| --- | --- |
| 기본 실행·`--watch`·`--tray` | `main → normalize_default_mode → run_watch → WatchSession::begin` → 인스턴스·설정 락, 프로파일, PID·대상 검증 → 트레이/WinEventHook와 주기 재평가 → `run_reflow_step → ensure_running` → 헬퍼 프로토콜, EXE·DLL 핀, 대상 락 및 QML 구조·기하 검증 → 적용·유지·복원 상태 파일과 트레이 결과. 대상 없음은 트레이에서 대기로, 미검증 대상은 관찰로 이동한다. [진입점](crates/qt6-app/src/main.rs) · [상주 루프](crates/qt6-app/src/commands/watch/mod.rs) · [헬퍼](native/reflow/injector.c) |
| 단발/레거시 적용 | `run_apply` 또는 `run_legacy_apply_step → Engine::apply` → 대상 세대·스냅샷·변경 게이트 → 창 표식 및 원래 가시 상태를 저널에 기록 → Win32 숨김 → 결과 출력 또는 트레이 상태. 저널 쓰기 실패 시 새 은닉을 중단한다. [단발 적용](crates/qt6-app/src/commands/apply.rs) · [엔진](crates/qt6-engine/src/state.rs#L285) |
| 중지·복원 | `--stop → stop_running_watcher → watch-stop.request → teardown → watch-exit.result`. 트레이에서 차단 끄기와 수동 복원은 `restore_blocking_with`를 공유한다. `--off` 및 `--restore-and-exit → run_restore`는 독립 실행에서 리플로우 잔재와 저널을 점검한다. HWND 복원은 PID·생성 시각·창 표식·소유자 조건을 확인한다. [중지](crates/qt6-app/src/runtime/instance.rs#L113) · [독립 복원](crates/qt6-app/src/commands/restore.rs#L8) |
| 시작프로그램 및 설정 | 트레이 또는 CLI → 등록/해제·`--startup-status` → 설정 트랜잭션과 HKCU 상태 조회·변경 → 로그인 시 트레이 실행 및 저장된 차단 의도 적용. 상태 조회는 레지스트리를 읽고 설정을 쓰지 않는다. [시작프로그램](crates/qt6-app/src/commands/startup.rs) |
| 업데이트 | 트레이 확인 워커 또는 CLI → 제한 시간·재시도가 있는 HTTP → 서명, 만료, 버전, 아티팩트 경로·크기·해시 검증 → 설치별 배타 핸들 획득 및 스테이징 → 핸들을 받은 업데이터가 이전 프로세스 종료 대기, 백업, EXE 교체 → 상주가 있었으면 새 프로세스 준비 확인, 실패 반환 시 롤백. [HTTP](crates/qt6-app/src/update/http.rs) · [매니페스트](crates/qt6-app/src/update/manifest.rs) · [교체](crates/qt6-updater/src/install.rs) |
| 진단 | `--inspect`, `--dump-tree`, `--shadow`, `--self-check` → 대상/프로파일/상태 조회 → 텍스트·JSON 또는 트레이 상태. 창 제목은 기본적으로 가리고 `--no-redact`로 명시 해제할 수 있다. [덤프](crates/qt6-app/src/commands/dump_tree.rs) · [정제](crates/qt6-app/src/runtime/redact.rs) |

## 3. Audit Coverage & Limitations

- [README](README.md), [CLAUDE](CLAUDE.md), [AGENTS](AGENTS.md), [품질 게이트](QT6_QUALITY_GATES.md), [기존 네이티브 감사](NATIVE_AUDIT.md), Cargo·CI·빌드·릴리스 설정을 대조했다. §10~11의 기존 조치 이력을 유지하고 이 리비전의 이슈 번호를 ISSUE-016부터 부여했다.
- CodeGraph MCP에서 `run_watch → run_reflow_step → ensure_running → stop_with`, `register_login_startup_with_mode → AppSettings::try_update → update_with_guard → load` 호출 사슬을 확인했다. 호출자와 테스트 영향 범위를 조회해 `Engine::apply/restore/prepare_generation`, `run_restore → RestoreJournal::load/save`, `teardown → stop_with_budget/summarize_exit`, `update_executable_with → PreparedInstall::commit/launch_verified/recover_interrupted_swap`을 추적했다.
- 그래프에서 생략된 소스와 Rust↔헬퍼 CLI↔C/Qt, 파일 기반 IPC, Win32 반환값 및 CI 설정은 관련 분기를 직접 읽어 보완했다. 실기 타이밍·권한·파일 시스템 장애는 그래프에서 증명할 수 없다. 아래 Confirmed에는 제어 흐름으로 확인한 경우가 포함되며 재현 수준을 각 근거에 명시했다.
- Windows x64 MSVC·Rust 1.100.1에서 `cargo test --workspace` **268건 통과**, `cargo fmt --all -- --check`와 `cargo clippy --workspace --all-targets -- -D warnings` 통과. 임시 APPDATA를 사용했으며 FakeWin32, 분리 프로세스, 루프백 HTTP, 업데이터 교체·잠금 인계 및 복구 테스트를 포함한다. `cargo test -p qt6-app --example sign_update` 4건 통과.
- 기존 네이티브 산출물에서 `--protocol-version` 결과 `qt6-reflow/3`, `--test-gates` 결과 `valid_candidate_accepted=true`, `qt_property_writes=0`을 확인했다. 기존 산출물의 합성 검증이며 이번 감사에서 네이티브를 다시 빌드하지 않았다.
- 실제 카카오톡 광고 적용·재등장·복원·강제 종료, 실사용 HKCU/Explorer 로그인, Windows 10·다중 세션, 운영 GitHub 릴리스 다운로드·교체는 **NOT_RUN**이다. 합성 픽스처 근거로 실기 `PASS` 또는 `SUPPORTED_SPOT`을 부여하지 않았다. Linux/macOS는 제품 지원 대상에서 제외되며 비Windows 변경 명령의 종료 코드 2 분기를 소스로 확인했다.

## 4. High-Risk Issues

### [ISSUE-016] 읽을 수 없는 복원 저널을 빈 저널로 덮어쓴다

- **위치:** `RestoreJournal::load/save`, `Engine::load_journal`, `run_restore`. [저널 읽기](crates/qt6-engine/src/journal.rs#L113) · [저널 쓰기](crates/qt6-engine/src/journal.rs#L174) · [복원 종료 판정](crates/qt6-app/src/commands/restore.rs#L54)
- **우선순위:** High
- **신뢰도:** Confirmed
- **문제:** `read_to_string` 오류는 파일 부재와 동일한 빈 저널로 바뀐다. `run_restore`는 `journal_loaded=false`여도 빈 상태로 복원·저장을 진행하고, 저장이 성공하면 종료 코드 0으로 끝날 수 있다.
- **발생 조건:** 기존 복원 항목이 있는 저널이 잠깐 읽히지 않은 뒤 저장 시점에 다시 쓰기 가능해지거나, 바이트가 유효하지 않은 UTF-8이 된 경우.
- **영향:** 남아 있던 복원 기록 또는 진단에 필요한 원본이 사라진다. 같은 대상 세대에서 남은 숨김은 저널 기반 복원으로 풀지 못할 수 있다.
- **근거:** 코드 흐름 확인. 읽기 실패는 JSON 파싱 오류의 격리 분기에도 들어가지 않는다. 단발·상주 역시 로드 실패를 별도 상태로 유지하지 않는다.
- **반증 확인:** 원자 저장은 완전한 JSON으로 교체하는 데 유효하다. 잘못 읽은 빈 상태의 저장도 성공한다. `prepare_generation`과 소유권 펜스는 로드된 기록에만 적용된다. 독립 복원에는 `loaded`를 종료 실패로 반영하는 분기가 없다.
- **호출/영향 범위:** CodeGraph에서 `run_restore → RestoreJournal::load`, `run_apply/WatchSession::begin → Engine::load_journal`, `run_restore → Engine::save_journal`을 확인했다.
- **권장 수정 방향:** 파일 없음, 파싱/인코딩 손상, 일시 읽기 오류를 구분한다. 일시 오류에서는 해당 저널 저장과 새 HWND 변경을 보류하고, 손상 원본의 격리 성공 여부와 복원 미확인을 보고한다.
- **필요한 회귀 테스트:** FakeWin32 소유 창이 숨겨진 상태에서 첫 읽기만 실패하게 한다. 복원 결과가 미확인이고 파일 바이트가 보존되며, 읽기 정상화 후 같은 세대에서 복원되는지 확인한다. 비 UTF-8 파일은 원본 격리와 종료 코드 5를 확인한다.

### [ISSUE-017] 네이티브 리플로우가 복구 흔적보다 먼저 화면을 변경한다

- **위치:** `injector.c::wmain`, `payload.c`의 적용 작업, `ReflowRuntime::stop_with_budget/Drop`, `unclean_shutdown_info`. [첫 적용](native/reflow/injector.c#L928) · [적용 상태 기록](native/reflow/injector.c#L1010) · [상태 판정](crates/qt6-app/src/reflow/state.rs#L23)
- **우선순위:** High
- **신뢰도:** Likely
- **문제:** `OP_APPLY`가 Loader를 숨긴 뒤 1초를 기다리고 재검사와 진단 파일 작성을 마쳐야 `APPLIED_EXPERIMENT`를 기록한다. 첫 QML 변경 전에는 이번 세션을 복구 대상으로 표시하지 않는다.
- **발생 조건:** 첫 QML 변경 후 최초 상태 기록 전에 헬퍼가 강제 종료되고 카카오톡은 계속 살아 있다. 부모까지 함께 종료되거나 부모가 헬퍼를 강제 종료하는 경우를 포함한다.
- **영향:** 앱 시작 시 잔재 감지가 빠질 수 있다. 다음 헬퍼는 소유권 없는 숨겨진 Loader를 인수하지 않으므로 카카오톡 재시작 전까지 자동 복원이 제한된다.
- **근거:** `OP_APPLY → Sleep → OP_INSPECT → write_state` 순서를 소스로 확인했다. 실제 GUI에서 중단 타이밍을 재현하지 않았다.
- **반증 확인:** 정상 오류 분기의 `restore_tail`, 부모 종료 감시 및 대상 락을 확인했다. 부모 감시는 홀드 루프 안에서 실행된다. 헬퍼가 해당 구간에서 강제 종료되면 복원 꼬리도 실행되지 않는다. 이전 상태가 정상 종료이거나 파일이 없으면 현재 파서는 깨끗한 상태로 취급한다.
- **호출/영향 범위:** CodeGraph의 `run_watch → run_reflow_step → ReflowRuntime::ensure_running` 뒤 CLI 경계를 대조했다. 시작 복구 `WatchSession::begin` 및 독립 복원 `run_restore`가 상태 파일을 사용한다.
- **권장 수정 방향:** 최초 QML 변경 전 세션·대상 세대가 포함된 미확인 상태를 기록하고, 소유권 확인된 복원 또는 확인된 대상 종료 시 해제한다.
- **필요한 회귀 테스트:** 격리 QML 픽스처에서 적용 전, 첫 변경 직후, 최종 적용 상태 직후 각각 중단한다. 첫 변경 직후에는 복원 또는 미확인이 보고되고, 다음 세션이 소유권 없이 기존 Loader를 인수하지 않는지 확인한다.

### [ISSUE-018] 상주 종료가 이미 알려진 리플로우 미복원을 성공으로 보고한다

- **위치:** `teardown`, `ReflowRuntime::stop_with_budget`, `restore_blocking_with`. [종료 판정](crates/qt6-app/src/commands/watch/mod.rs#L136) · [헬퍼 상태 소거](crates/qt6-app/src/reflow/runtime.rs#L205) · [트레이 복원 판정](crates/qt6-app/src/commands/watch/round/menu.rs#L126)
- **우선순위:** High
- **신뢰도:** Confirmed
- **문제:** 헬퍼 복원에 실패해도 런타임이 자식 핸들을 비운다. 이후 `teardown`은 자식이 없으면 현재 호출의 `Ok(())`만 반영하며, 남아 있는 네이티브 상태 파일 또는 앞선 실패를 확인하지 않는다.
- **발생 조건:** 차단 끄기, 수동 복원 또는 자동 재시도 정리에서 `RESTORE_FAILED`가 남고 헬퍼는 종료된 뒤 사용자가 상주를 종료한다. 레거시 복원과 저널 저장은 성공한다.
- **영향:** 카카오톡 레이아웃이 미복원인 상태에서 완료 결과 및 종료 코드 0이 남는다. 해당 요청과 ID가 일치하면 `--stop` 역시 복원 후 종료로 보고한다.
- **근거:** 종료된 자식을 정리한 뒤 미확인 상태에 대해 오류를 반환하는 첫 호출과, 자식이 없어서 성공을 반환하는 두 번째 호출의 코드 흐름을 확인했다.
- **반증 확인:** 트레이 수동 복원에는 잔재 파일 확인이 있고, 중지 요청 ID 확인은 오래된 완료 파일을 배제한다. 상주 종료가 새로 쓰는 결과 자체가 잘못 판정되므로 요청 ID 확인으로는 해결되지 않는다.
- **호출/영향 범위:** CodeGraph의 `teardown → stop_with_budget / summarize_exit`, `run_stop → stop_running_watcher`를 상태 파일·종료 코드와 대조했다. `--update`도 종료 결과를 읽는다.
- **권장 수정 방향:** 트레이·상주 종료·독립 복원의 네이티브 미확인 판정을 공유한다. 확인된 복원 전까지 미확인 상태를 세션에 유지한다.
- **필요한 회귀 테스트:** 종료된 헬퍼의 `RESTORE_FAILED` 상태를 주고 트레이 복원 → `--stop`을 실행한다. 두 경로에서 미확인, 최종 종료 코드 5 및 요청 ID가 일치하는 미확인 결과를 기대한다.

### [ISSUE-019] 읽기 오류가 저장된 차단 끄기 의도를 기본값으로 바꾼다

- **위치:** `AppSettings::load/update_with_guard`, `WatchSession::begin`. [설정 읽기](crates/qt6-app/src/settings.rs#L117) · [차단 의도 적용](crates/qt6-app/src/commands/watch/session/begin.rs#L60)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** 설정 읽기 오류는 기본값 `blocking_enabled=true`가 된다. 저장 경로는 바이트 읽기 성공을 검사한 뒤 파일을 다시 열어 파싱한다. 첫 읽기에 성공하는 비 UTF-8 파일도 두 번째 읽기에서 기본값이 되며 격리 없이 교체될 수 있다.
- **발생 조건:** 저장된 꺼짐 설정을 일시적으로 읽을 수 없음, 비 UTF-8 손상, 또는 첫 읽기 직후 두 번째 읽기 실패.
- **영향:** 로그인·더블클릭 시 이미 꺼둔 차단이 다시 시작할 수 있다. 별개 설정을 갱신하는 작업에서 기존 의도와 손상 원본이 함께 소실될 수 있다.
- **근거:** 코드 흐름 확인. 손상본 격리는 유효한 UTF-8에서 JSON 파싱이나 스키마 검증이 실패했을 때만 수행한다.
- **반증 확인:** 뮤텍스는 협조하는 쓰기 호출을 직렬화한다. 저장 전 검사도 첫 파일 읽기가 실패하면 콜백을 보호한다. 협조하지 않는 외부 파일 잠금이나 유효하지 않은 인코딩은 처리하지 못한다.
- **호출/영향 범위:** CodeGraph의 `begin → load`, `register_login_startup_with_mode → try_update → update_with_guard → load`. 트레이 차단 의도 저장과 로그인 자동 복구도 영향을 받는다.
- **권장 수정 방향:** 한 번 읽은 바이트를 해석하고 파일 부재와 읽기 실패를 구분한다. 기존 의도를 확인할 수 없으면 상주를 관찰로 시작하고 파일을 보존한다.
- **필요한 회귀 테스트:** 저장값이 `false`인 상태의 일시 읽기 실패와 비 UTF-8 설정을 각각 주입한다. 새 변경은 실행되지 않고, 갱신 오류와 원본 보존 또는 격리가 확인되어야 한다.

### [ISSUE-020] 시작프로그램 등록과 사용자 설정이 부분 성공한다

- **위치:** `register_login_startup_with_mode`, `unregister_login_startup`, `heal_login_startup_if_wanted`, `AppSettings::update_with_guard`. [등록·해제](crates/qt6-app/src/commands/startup.rs#L108) · [자가 복구](crates/qt6-app/src/commands/startup.rs#L185) · [설정 커밋](crates/qt6-app/src/settings.rs#L117)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** `Run`·`StartupApproved` 변경이 먼저 일어나고 JSON 저장은 나중에 실행된다. 후속 실패 시 이미 성공한 레지스트리 변경을 되돌리지 않으며, 다음 실행의 자가 복구는 이전 JSON 의도를 사용한다.
- **발생 조건:** `Run` 제거 성공 후 JSON 저장 실패, 또는 `--register-startup --shadow`에서 레지스트리 등록 성공 후 JSON 저장 실패. `Run` 쓰기 성공 후 승인 처리 실패도 같은 경계에 있다.
- **영향:** 등록을 해제했어도 다음 앱 실행 때 예전 의도로 다시 등록될 수 있다. 관찰 모드 등록 실패 뒤 실제 로그인에서는 예전 차단 의도가 적용될 수 있다.
- **근거:** 콜백 호출 → 설정 편집 → `save` 순서와 자가 복구 조건을 확인했다. §11에서도 HKCU와 파일 사이의 원자성은 남은 문제로 기록되어 있다.
- **반증 확인:** 조치된 ISSUE-011/015는 락 획득 실패 시 외부 변경을 막고 레지스트리 실패 시 새 설정을 저장하지 않는다. 뒤쪽 저장의 실패를 복구하거나 앞선 레지스트리 변경을 취소하는 코드는 없다.
- **호출/영향 범위:** CodeGraph의 `run_startup/트레이 → register_login_startup_with_mode 또는 unregister_login_startup → try_update`와 `begin → heal_login_startup_if_wanted → register_login_startup`.
- **권장 수정 방향:** 변경 전의 레지스트리 값과 의도를 보존하고 후속 실패 시 원상복구한다. 중단 시 재개할 수 있는 기록을 두고 자가 복구에서 미완료 작업을 먼저 해석한다.
- **필요한 회귀 테스트:** 레지스트리 대역에서 `Run` 변경 직후 승인 쓰기 또는 JSON rename을 실패시킨다. 재실행 후 등록 상태와 저장 의도가 모두 이전 값이거나 일관된 최종 값이어야 한다.

### [ISSUE-021] 동시에 보낸 중지 요청의 결과를 일부 호출자만 확인한다

- **위치:** `stop_running_watcher_with`, `write_stop_request/take_stop_request`, `teardown`. [중지 대기](crates/qt6-app/src/runtime/instance.rs#L122) · [중지 신호](crates/qt6-app/src/exit_report.rs#L120) · [결과 파일](crates/qt6-app/src/exit_report.rs#L152)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** 여러 호출자가 하나의 `watch-stop.request` 파일을 각자의 ID로 교체한다. 감시기는 ID 하나만 소비해 완료 상태를 쓰므로 나머지는 실제로 복원된 경우에도 미확인으로 끝날 수 있다.
- **발생 조건:** `--stop` 두 번, 또는 `--stop`과 별도의 `--update`가 시간차를 두고 들어오며 감시기가 두 요청 사이에 종료 처리를 시작하지 못한다. 이미 첫 ID를 소비한 뒤 두 번째 ID가 도착해도 결과는 하나뿐이다.
- **영향:** 종료 코드 5가 실제 복원 결과와 달라진다. 업데이트는 미확인 경고를 남기고 교체를 계속할 수 있다.
- **근거:** 단일 파일 교체와 요청별 정확 일치 판정의 코드 흐름을 확인했다.
- **반증 확인:** 원자 교체는 쓰기 중간값을 막고 이전 요청의 결과 오인을 막아 준다. 두 호출자는 처음 뮤텍스 획득에 실패한 뒤 각자의 요청을 쓰므로 감시기 쪽 뮤텍스가 이 경쟁을 없애지 않는다.
- **호출/영향 범위:** CodeGraph의 `run_stop/acquire_instance_for_update → stop_running_watcher → write_stop_request`와 `run_watch → take_stop_request → teardown → write_exit_result`.
- **권장 수정 방향:** 감시 세대별로 진행 중인 중지 요청과 결과에 여러 호출자가 합류하도록 하거나, 요청별 응답을 유지한다.
- **필요한 회귀 테스트:** 동일한 가짜 감시기에 두 호출자를 붙이고 감시기 읽기 전과 읽기 직후에 각각 두 번째 쓰기를 실행한다. 같은 세대의 실제 복원 결과를 두 호출자가 확인해야 한다.

### [ISSUE-022] 교체 후 준비 확인 전에 업데이터가 중단되면 롤백을 재개하지 않는다

- **위치:** `update_executable_with`, `launch_verified`, `recover_interrupted_swap`. [교체 이후 준비 확인](crates/qt6-updater/src/install.rs#L97) · [준비 신호](crates/qt6-updater/src/readiness.rs#L43) · [중단 복구 조건](crates/qt6-updater/src/backup.rs#L70)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** EXE 교체가 끝난 뒤에 새 프로세스 준비를 확인한다. 그 사이 강제 종료되면 기본 경로가 존재하므로 이후 중단 복구는 완료 여부를 판정하지 않는다.
- **발생 조건:** 상주를 재실행하는 업데이트에서 교체 성공 후 새 버전 준비 승인이 끝나기 전에 업데이터가 중단된다. 새 버전에 기동 오류가 있을 때 사용자 영향이 커진다.
- **영향:** 검증되지 않은 새 본체가 기본 경로에 남고 상주 감시가 재개되지 않을 수 있다. 백업이 남아 있으면 독립 업데이터의 수동 복구가 가능하다.
- **근거:** 코드 흐름 확인. 기존 `--recover` 픽스처는 기본 EXE 부재 복구를 검증한다. 이 감사에서 교체 후 강제 종료 타이밍은 별도로 재현하지 않았다.
- **반증 확인:** 락과 백업은 동시 교체를 막고 정상 오류 반환 시 롤백한다. 새 프로세스가 오류를 반환하더라도 업데이터가 이미 종료된 경우 해당 롤백 분기는 실행할 수 없다.
- **호출/영향 범위:** CodeGraph의 `qt6-updater::main → update_executable_with → PreparedInstall::commit/launch_verified` 및 `recover_interrupted_swap`. 로그인·트레이의 다음 실행은 기본 EXE를 사용한다.
- **권장 수정 방향:** 설치 트랜잭션의 교체·준비 확인 단계를 지속 기록하고, 복구 진입점이 기본 경로가 존재해도 미완료 단계를 처리하도록 한다.
- **필요한 회귀 테스트:** 임시 설치 폴더에서 교체 직후와 준비 신호 직후에 헬퍼를 각각 중단한다. 기동 실패하는 새 EXE는 이전 EXE로 돌아가고, 승인 완료된 새 EXE는 그대로 유지되어야 한다.

### [ISSUE-023] 중단 복구의 한 경로가 해시 불일치 백업을 기본 EXE로 복원한다

- **위치:** `recover_interrupted_swap`, `verify_backup_hash`, `restore_previous_version`. [중단 복구](crates/qt6-updater/src/backup.rs#L37) · [롤백 검증](crates/qt6-updater/src/transaction.rs#L205) · [기존 픽스처](crates/qt6-updater/tests/swap.rs)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** 설치 진입 시 기본 EXE가 비어 있는 경우의 중단 복구는 백업 해시 불일치를 경고로 처리하고 백업을 기본 경로로 이동한다. 해시 파일 읽기 실패도 파일이 없는 구버전과 같은 방식으로 통과한다.
- **발생 조건:** 교체 중단으로 기본 EXE가 없고 백업이 손상됐거나 해시 파일을 읽을 수 없는 상태에서 교체 경로가 다시 시작된다.
- **영향:** 손상된 복구 사본이 기본 경로에 놓이고, 후속 스테이징 검증이 실패하면 그 상태가 남는다.
- **근거:** `recover_with_tampered_backup_warns_but_restores`가 불일치 백업 채택을 기대하고, 전체 워크스페이스 실행에서 통과했다.
- **반증 확인:** 독립 `--recover`와 기동 롤백은 일반적으로 해시 불일치를 거부한다. 설치의 선행 복구는 `enforce=false`이며 정상 업데이트의 서명·해시 검증은 신규 아티팩트에 적용된다.
- **호출/영향 범위:** CodeGraph의 `update_executable_with → recover_interrupted_swap → verify_backup_hash`와 독립 복구 분기를 대조했다.
- **권장 수정 방향:** 일치, 불일치, 구버전 기록 부재, 읽기 오류를 구분한다. 손상 가능성이 있는 사본은 보존하고 복구 실패를 보고한다.
- **필요한 회귀 테스트:** 기본 경로가 없을 때 해시 일치, 불일치, 파일 없음, 읽기 거부를 각각 주입한다. 정책을 만족한 사본만 기본 경로로 이동하고 불일치·읽기 거부에서는 백업을 보존해야 한다.

## 5. Potential Functional Gaps

| 판정 | 확인 내용 |
| --- | --- |
| Confirmed Gap | **상주 종료 뒤 `--stop`의 복구 상태 조회.** 인스턴스 락을 즉시 획득하면 `NotRunning`으로 끝난다. 이전 비정상 종료의 잔재 조회는 별도 복원 명령에 있다. 자동화가 중지 여부와 기존 잔재 여부를 함께 확인할 수 있는 결과가 있으면 상태 해석이 명확해진다. [중지 분기](crates/qt6-app/src/runtime/instance.rs#L133) · [별도 복원](crates/qt6-app/src/commands/restore.rs#L23) |
| Confirmed Gap | **실제 레이아웃 확인을 포함하는 업데이트 검증.** 준비 신호는 세션 초기화와 짧은 생존만 확인한다. KakaoTalk 미실행 중에도 로그인 상주를 승인해야 하므로 이 계약은 합리적이다. 변경 실패를 사후 진단하려면 초기화 준비와 레이아웃 검증 결과를 별도로 기록할 필요가 있다. [준비 신호](crates/qt6-updater/src/readiness.rs#L13) |
| Likely Gap | **`Local` 폴백과 공유 제어 파일 범위.** 세션별 중지 토큰은 다른 ID에 반응하지 않도록 한다. 같은 APPDATA에 두 상주가 접근하면 상태 JSON, 중지 파일, 저널 경로까지 분리되지는 않는다. 대상별 네이티브 락은 동일 PID 작업을 직렬화한다. 서로 다른 대상과 `Local` 폴백이 함께 열리는 Windows 다중 세션은 NOT_RUN이다. [경로 생성](crates/qt6-app/src/config.rs#L52) · [헬퍼 제어 경로](crates/qt6-app/src/reflow/runtime.rs#L94) · [중지 토큰](crates/qt6-app/src/reflow/state.rs#L95) |
| Likely Gap | **대상 교체와 동시 실행 구분.** 시작 시 잔재 PID와 현재 선택된 PID가 다르면 파일을 지운다. 두 프로세스가 모두 살아 있고 다른 대상이 선택된 경우 기존 기록을 보존해야 할 수 있다. 실제 다중 인스턴스는 NOT_RUN이다. [잔재 정리](crates/qt6-app/src/reflow/state.rs#L72) |
| Confirmed Gap | **호환되지 않는 인접 업데이터의 폴백.** 인접 파일이 없거나 형식 검사에 실패하면 내장 사본을 쓴다. 인접 파일을 스테이징한 뒤 프로토콜 검사에서 실패하면 안내와 함께 중단한다. 현재 릴리스 정책에 맞는 동작이며 자동 복구 범위를 넓힐 때의 후보다. [업데이터 선택](crates/qt6-app/src/update/staging/helper.rs#L106) · [프로토콜 확인](crates/qt6-app/src/update/staging/launch.rs#L58) |

## 6. Documentation Mismatches

- **설정 파일명.** CLAUDE의 `qt_settings.json`은 실제 `qt6_settings.json`과 다르다. [CLAUDE 상태 파일](CLAUDE.md#L54) · [상수](crates/qt6-app/src/config.rs#L13)
- **서명 승인 조건.** README는 `Kakao Corp.` 서명을 필수 조건으로 설명한다. 구현은 OS 검증을 통과한 내장 서명을 요구하고, 그 위에서 프로파일 해시 핀 일치 또는 프로파일 신뢰 서명자 일치를 허용한다. 기본 핀의 실제 서명자가 다르다는 의미는 아니며, 승인 논리가 문서보다 구체적이다. [README](README.md#L84) · [검증기](crates/qt6-engine/src/verifier.rs#L53)
- **자체 업데이트 후 호환.** README의 서명 유효 시 차단이 계속된다는 문구에 실제 전제 조건을 붙여야 한다. EXE·Qt DLL 핀 생성과 네이티브 구조·기하 검사가 통과해야 하며, README의 다른 항목은 구조 변경 시 거부한다고 설명한다. [지원 안내](README.md#L51) · [핀 생성](crates/qt6-app/src/runtime/target.rs#L155) · [기하 조건](native/reflow/injector.c#L941)
- **중단 복구와 내장 업데이터.** README가 설명하는 기본 EXE 부재 시 복구는 인접 독립 헬퍼가 있어야 가능하다. 인접 헬퍼가 없는 상태에서 내장본으로 업데이트를 시작할 수 있으므로, 이 조건과 ZIP에서 헬퍼를 다시 확보하는 절차를 안내할 필요가 있다. [사용 안내](README.md#L98) · [내장 폴백](crates/qt6-app/src/update/staging/helper.rs#L106) · [릴리스 빌드](docs/RELEASE.md#L58)

## 7. Recommended Fix Plan

### Phase 1 — Immediate

1. 저널 로드를 오류 타입이 있는 결과로 바꾸고 읽기 실패 시 복원 정보 덮어쓰기와 새 레거시 변경을 막는다. ISSUE-016.
2. 첫 네이티브 변경 전에 복원 미확인 상태를 남기고 상주 종료까지 동일한 복원 판정을 쓴다. ISSUE-017·018.
3. 업데이트 교체와 준비 승인을 기록하는 단계, 그리고 일관된 백업 검증 정책을 추가한다. ISSUE-022·023.

### Phase 2 — Stability

1. 설정 파일을 한 번 읽고 사용자 의도를 확인할 수 없으면 관찰로 시작한다. HKCU와 설정의 부분 성공에 보상·재시도 절차를 추가한다. ISSUE-019·020.
2. 같은 감시기에 도착한 동시 중지 요청이 종료 결과를 공유하도록 한다. ISSUE-021.
3. Windows 다중 세션에서 제어 파일의 범위, 서로 다른 대상, 네트워크 장애·복구 및 인접 헬퍼 유무를 격리 환경에서 검증한다. 실제 정책과 일치하도록 README·CLAUDE를 갱신한다.

### Phase 3 — Structural

1. 헬퍼와 Rust가 공통으로 해석하는 복원 상태 전이 및 대상 세대 식별 계약을 정의한다.
2. 설정·저널·업데이터에 읽기 오류, 파일 교체 실패, 관찰 가능 중단 지점을 주입할 수 있는 경계를 둔다. CI에 장애 시나리오를 추가하고 실기 증거와 합성 결과를 구분해 기록한다.

## 8. Test Recommendations

| 유형 | 입력·조건 | 기대 결과 |
| --- | --- | --- |
| Unit | 저널·설정에 부재, 접근 거부, 깨진 UTF-8, 미래 스키마를 각각 제공한다. | 각 오류 상태가 구분되고 일시 오류에서 원본과 의도가 보존된다. ISSUE-016·019. |
| Integration | FakeWin32 창과 소유권 표식을 둔 상태에서 저널의 첫 읽기를 실패시키고 다음 읽기를 성공시킨다. | 첫 명령은 미확인으로 끝나고 새 숨김이 없으며, 재시도는 소유 창만 복원한다. ISSUE-016. |
| End-to-End | 격리된 Windows·QML 픽스처에서 적용 후와 복원 중 헬퍼를 각각 중단하고 앱을 재시작한다. | 복원되거나 재시작 안내가 포함된 미확인 상태가 남는다. 트레이·CLI·결과 파일의 판정이 일치한다. ISSUE-017·018. |
| Concurrency | 임시 앱 데이터와 테스트 전용 뮤텍스로 두 중지 호출을 읽기 전후 각각 겹치게 한다. | 두 호출자는 같은 감시 세대 결과를 받고 다른 세대의 오래된 성공을 읽지 않는다. ISSUE-021. |
| Regression | 레지스트리 대역에서 등록·해제 성공 직후 설정 저장을 실패시키고 자가 복구를 실행한다. | 실패한 등록은 의도치 않게 실행되지 않고 해제 요청이 예전 설정 때문에 되살아나지 않는다. ISSUE-020. |
| Platform-specific | Windows 10/11의 격리 설치 두 곳에서 비ASCII 경로, 실행 이미지 잠금, 준비 신호 전후 헬퍼 중단, 백업 해시 불일치와 읽기 거부를 적용한다. | 설치별 잠금이 독립이고 이전 EXE를 복구하거나 실패를 명시한다. 손상된 백업은 기본 경로로 옮기지 않는다. ISSUE-022·023. |
| Network / E2E | 루프백 서버에서 지연·503·연결 중단·틀린 크기·틀린 서명을 순서별로 반환한다. | 제한된 재시도 뒤 명확히 실패하고 부분 다운로드가 제거된다. 설치 EXE는 유지되며 먼저 멈춘 상주는 기동 확인까지 검증한다. |
| Platform-specific | Windows 격리 세션에서 로그인·Explorer 늦은 시작, Global 획득 실패, 공유 APPDATA 및 서로 다른 대상 PID를 조합한다. | 트레이가 재등록되고 특정 세션을 중지해도 다른 세션의 대상·복원 기록이 유지된다. |

## 9. Final Assessment

| 항목 | 평가 | 근거 |
| --- | --- | --- |
| Functional Correctness | Needs Work | 기본 흐름과 변경 게이트는 마련되어 있다. 일부 정상 사용자 명령에서 복원 결과와 실제 상태가 어긋난다. |
| Runtime Stability | Needs Work | 드리프트 보류, 후크 폴백, 백오프가 있다. 헬퍼 강제 중단 시 복구 상태가 빠지는 구간이 남는다. |
| Data Integrity | High Risk | 복원 저널이 읽기 오류 후 비워질 수 있고, 업데이트 복구 경로 간 백업 검증 정책이 다르다. |
| Error Resilience | Needs Work | 네트워크 오류의 제한 시간·재시도·부분 정리는 구현됐다. 파일과 레지스트리의 부분 성공 및 중단 뒤 상태 결정이 미흡하다. |
| Cross-platform Robustness | Acceptable | 제품 범위는 Windows x64이며 다른 OS의 변경 명령을 거부하는 분기가 있다. Windows 10·다중 세션 실기는 이번에 확인하지 못했다. |
| Test Confidence | Acceptable | 워크스페이스 268건과 린트·포맷 검사가 통과했다. 실제 광고가 노출된 UI와 장애 주입·복구 검증이 더 필요하다. |

실제로 먼저 수정할 세 문제는 **복원 저널 오류 시 기록 보존(ISSUE-016)**, **네이티브 최초 변경 전 복구 상태 기록(ISSUE-017)**, **상주 종료 시 리플로우 미복원 결과 전파(ISSUE-018)**다.

## 10. Remediation Status

§1~9는 수정 전 기준 리비전의 감사 기록이다. 아래는 후속 작업 트리에 반영한 변경이다.

| 이슈 | 후속 조치와 회귀 검증 |
| --- | --- |
| ISSUE-016 | 수정. 파일 부재와 읽기 실패를 구분한다. 일시적 읽기 오류에서는 저널을 쓰지 않고 종료 코드 5로 보고한다. 인코딩 손상 원본을 격리하고, 지원하지 않는 스키마는 원래 위치에 보존한다. Windows 파일 잠금을 해제한 뒤 FakeWin32 소유 창을 복원하는 테스트를 추가했다. |
| ISSUE-017 | 수정. 헬퍼가 첫 QML 변경 전에 대상 PID·생성 시각과 `APPLY_PENDING`을 동기화해 기록한다. 시작 취소도 첫 변경 전에 확인한다. Rust 픽스처는 잔재가 남은 세대와 종료된 세대를 구분한다. |
| ISSUE-018 | 수정. 트레이 복원과 상주 종료가 같은 미복원 판정을 사용한다. 자식 핸들이 사라져도 남은 제어 상태를 판정에 반영하고, `--stop`은 감시기 없이도 리플로우 잔재를 알려준다. |
| ISSUE-019 | 수정. 설정을 한 번 읽어 검증하고, 손상 바이트를 격리한다. 저장된 설정을 확인하지 못한 트레이는 관찰 모드로 시작한다. 잘못된 UTF-8을 사용한 픽스처를 추가했다. |
| ISSUE-020 | 수정. 시작프로그램 저장 전에 HKCU 두 값과 설정의 이전 상태를 기록한다. 레지스트리 변경 또는 설정 저장이 실패하면 되돌리고, 중단된 복구는 다음 상주 시작이나 설정 변경에서 다시 시도한다. 저장 실패와 복구 재시도는 레지스트리 대역에서 검증한다. |
| ISSUE-021 | 수정. 같은 감시기에 보낸 중지 요청은 식별자를 공유한다. 새 감시기의 요청 초기화와 호출자의 새 요청 발행을 직렬화한다. 테스트 전용 뮤텍스를 사용해 두 호출자의 완료·미확인 결과를 확인한다. |
| ISSUE-022 | 수정. EXE 교체부터 준비 승인까지 설치 기록을 유지한다. 중단되면 기본 EXE가 있어도 다음 상주 시작이나 최신 독립 헬퍼에서 이전 버전을 복구할 수 있다. 준비 전후의 디스크 상태 및 실제 업데이터 CLI의 락 인계 복구를 검증한다. |
| ISSUE-023 | 수정. 복구 경로가 같은 백업 해시 정책을 사용한다. 불일치와 읽기 오류에서는 사본을 보존하고 중단한다. 해시 파일이 없는 구형 설치는 새 트랜잭션 기록이 없는 경우에만 호환 처리한다. |

공유 APPDATA에서는 `Local` 뮤텍스 폴백에도 배타 파일 핸들을 유지한다. 대상 종료는 선택된 PID 대신 기록된 세대와 전체 열거 결과로 판정한다. 업데이터 프로토콜을 3으로 올리고, 인접 헬퍼가 호환되지 않으면 내장 사본을 검증한다. 다운로드·검증은 상주 종료 전에 수행하고, 상주 준비와 레이아웃 적용은 별도 로그에 남긴다. 실제 카카오톡 UI·실사용 레지스트리·Windows 10·다중 로그인 세션·운영 업데이터 검증은 **NOT_RUN**이다.

후속 검증은 Windows x64에서 수행했다. 워크스페이스 테스트 276건, 포맷 검사, 경고를 오류로 처리하는 Clippy가 통과했다. MSVC 네이티브 빌드와 자체 테스트, 네이티브 `qt6-reflow/3`, `--test-gates`, updater-first 잠금 릴리스 빌드와 업데이터 프로토콜 3, 격리 릴리스 사전 검증을 확인했다. 네이티브 게이트는 Qt 속성 쓰기 0건을 보고한 합성 검증이다.

| 이전 이슈 | 현재 리비전에서 재확인한 상태 |
| --- | --- |
| ISSUE-001 | 조치 유지. 단발 적용이 `prepare_generation`을 호출하고 저널 식별 키에 시작 시각이 포함된다. ISSUE-005는 동일 세대에서 은닉과 저널 저장 사이에 생기는 별도 결함이다. |
| ISSUE-002 | 부분 조치. 레거시 복원·저장 우선 및 강제 종료 4초 제한은 적용됐다. 최종 결과 조기 기록은 구현에서 확인되지 않았다 (ISSUE-007). |
| ISSUE-003 | 완화 유지. 인스턴스와 설정 모두 `Global` 우선 및 `Local` 폴백을 사용한다. 폴백 시 보호는 세션 범위이며 공유 파일 경로는 그대로다. 실제 다중 세션은 NOT_RUN이다. |
| ISSUE-004 | 부분 조치. 죽은 PID의 락을 즉시 회수하는 코드가 있다. 업데이터 인계 뒤 부모 PID가 죽었을 때의 판단과 기존 락 회수 경쟁은 ISSUE-006에 기록했다. |

아래 표와 §11은 이전 감사의 후속 조치 이력이다. 이번 감사에서 확인한 새 이슈(ISSUE-016~023)는 §4에 기록했다.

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

## 12. Follow-up Audit — Phase 1 추가 기능 감사 (E-01~E-04)

기준 리비전 `64bd2d3` + 작업 트리의 미커밋 Phase 1 변경(E-01 핀 일관성 테스트,
E-02 로그 시각·세션 헤더, E-03 `--self-check` 런타임 통합, E-04 릴리스 실기
검증 절차)이 감사 범위다. 제품 코드는 수정하지 않았고, 검증은 읽기 전용
실행(기존 테스트, 격리 `%TEMP%` 픽스처, 실제 `--self-check` CLI)과 코드
대조로만 수행했다. 신규 이슈 번호는 ISSUE-024부터 잇는다. P0(즉시 수정
결함)은 이번 범위에서 확인되지 않았다.

### 12.1 Executive Summary

**전체 위험도: Low.** 네 건 모두 기존 안전 불변조건(I01~I16,_MUTATION 게이트·
저널 원자 저장·서명 검증)을 우회하지 않는다. 쓰기 경로가 새로 생기지
않았고(E-01 테스트, E-03 읽기 전용 조회, E-02/E-04 로그·문서), 실행한
검증에서 데이터 변경·격리·PII 유출이 없음을 확인했다.

| 먼저 볼 문제 | 사용자 영향 |
| --- | --- |
| [ISSUE-024](#issue-024-self-check의-verified가-상주-게이트-판정과-다르다) | "차단이 왜 안 되는가" 판단 시 자가 점검과 상주 동작이 서로 다르게 보일 수 있다. |
| [ISSUE-026](#issue-026-핀-테스트가-프로파일-파일명을-고정해-교체-시-조용히-무력화된다) | 프로파일 교체 때 테스트만 옛 파일을 계속 검사해 핀 불일치 릴리스를 막지 못할 수 있다. |
| [ISSUE-025](#issue-025-세션-헤더의-mode가-실제-상주-형태와-어긋나고-once-분기는-도달할-수-없다) | 로그 1줄의 모드 표기가 실제와 다를 수 있다. 차단 동작에는 영향이 없다. |

데이터 손상 가능성은 확인되지 않았다. E-03 조회는 손상 픽스처에서도
바이트 불변·격리 없음·종료 코드 0 유지를 실측했다. E-04의 실기 실행과
증거 커밋은 이번 환경(카카오톡 미실행)에서 수행하지 못해 다음 릴리스로
이월한다.

### 12.2 Project Understanding (이번 범위 증분)

- E-01: `crates/qt6-app/tests/pin_consistency.rs`(신규)가 세 원천
  (`profiles/beta-26.9.2.447.json`, `scripts/experimental/reflow-profile.json`,
  `native/reflow/profile_pins.h`)의 EXE·Qt DLL 4종 핀 일치를 검사한다.
  런타임·네이티브 동작 변경 없음.
- E-02: `log.rs`의 `timestamp()`가 로컬 시각 + epoch 병기로 바뀌고,
  `WatchSession::begin`이 `session start version=… mode=… profile=…` 1줄을
  남긴다. 로그 소비처(파서)는 저장소에 없다.
- E-03: `--self-check(--json)`에 `runtime` 섹션(대상 검증·리플로우 잔재·
  설정·저널)이 추가됐다. `load_existing`·`RestoreJournal::load` 대신 순수
  읽기로 구현돼 손상 시 격리 rename이 일어나지 않는다.
- E-04: `docs/RELEASE.md` §4-1 실기 검증 단계와 `scripts/new_release.ps1`의
  최신 공개 증거 안내(경고만)가 추가됐다. 제품 코드 변경 없음.

### 12.3 Audit Coverage & Limitations

- 읽은 문서: `README.md`, `AGENTS.md`, `CLAUDE.md`, `QT6_QUALITY_GATES.md`,
  `docs/RELEASE.md`, `Cargo.toml`·`rust-toolchain.toml`, `.github/workflows/ci.yml`,
  `update.json`은 범위 외로 제외. `GEMINI.md`는 저장소에 없어 읽지 못했다
  (AGENTS.md 공통 규칙은 GEMINI.md 열람을 지시한다).
- CodeGraph CLI(`codegraph explore` + 사전 `codegraph sync`, 이미 최신)를
  사용해 `run_self_check → runtime_report → read_*` 호출 경로,
  `begin → log_event → timestamp` 호출 경로와 영향 범위(`log_event` 22개
  호출자, `begin` 단일 호출자 `run_watch`), `LOG_FILE`·`runtime.log` 소비처를
  조회하고, `muse.read_file`로 전문을 교차 확인했다.
- 핵심 흐름 추적: `--self-check` → `run_self_check` → `load_profile` +
  `runtime_report` → (`discover_target_pid` → `inspect_build`,
  `unclean_shutdown_info`, 설정·저널 순수 읽기) → 텍스트·JSON 출력·종료 0.
  `begin` → 가드·`runtime_paths` → 세션 헤더 → 설정·트레이·대상 탐색.
- 직접 실행한 검증 (제품 코드 무변경, 격리 경로만 사용):
  - `cargo test -p qt6-app --bin kakaotalk-qt6-adblocker self_check` 3건 통과,
    `--lib log::` 3건 통과, `--test pin_consistency` 1건 통과.
  - E-01 음성 확인: `profile_pins.h`의 `PIN_QT_CORE` 1글자 변조 시 테스트가
    정확한 불일치 메시지로 실패하고, 원복 후 통과함을 확인했다
    (원복은 `git diff` 무출력으로 확인).
  - E-03 종단 확인: 격리 `%TEMP%` APPDATA에 손상 설정·항목 1건 저널·
    `APPLIED_EXPERIMENT` 잔재를 두고 실제 `--self-check --json`/텍스트를
    실행했다. 저널 `ok pending=1`, 잔재 `s-9`/`APPLIED_EXPERIMENT`, 설정
    `unreadable`을 보고하고, 실행 전후 SHA-256 비교와 `.bak` 부재로
    바이트 불변·격리 없음을 확인했다.
  - `new_release.ps1`에 CI와 같은 파서 검사를 적용해 오류 0건을 확인했다.
- 미확인 영역(NOT_RUN): 카카오톡 실행 중 `target.found=true` 분기(대상
  검증·서명 경로 실측), E-04 실기 `live_reflow_check.ps1` 실행과 공개
  증거 커밋, Windows 10·다중 세션·ARM64 네이티브 빌드. ARM64 머신이라
  전체 게이트 재실행은 하지 않았고, 직전 작업의 전체 통과 기록과 이번
  범위의 목표 테스트 통과를 근거로 삼는다.

### 12.4 Findings

### [ISSUE-024] self-check의 `verified`가 상주 게이트 판정과 다르다

- **위치:** `read_target_status` → `crate::runtime::inspect_build`.
  [호출](crates/qt6-app/src/commands/self_check.rs#L90) ·
  [inspect 판정](crates/qt6-app/src/runtime/target.rs#L190) ·
  [게이트 판정](crates/qt6-engine/src/verifier.rs#L58)
- **심각도:** Low (진단 표시 1개, 무조작 영향 없음) · **우선순위:** Medium
  (E-03의 핵심 목적 "차단이 왜 안 되는가" 판단과 직결)
- **신뢰도:** Confirmed (코드 대조)
- **문제 및 발생 조건:** `inspect_build`의 `verified`는
  `sha 비어 있지 않음 && 서명자 있음 && (해시 일치 || 서명자 신뢰) &&
  실행 파일명 일치`다. 상주가 실제 적용 여부를 결정하는
  `TargetVerifier::verify`는 여기에 더해 `process_start != 0`을 요구한다.
  타깃 생성시각 조회가 일시적으로 0을 돌려주면(ISSUE-012가 확인한 실재
  조건) 상주는 관찰로 보류하면서 self-check는 `verified=true`를 찍는다.
  PID 재사용 TOCTOU에서도 두 호출의 판정이 엇갈릴 수 있다.
- **실제 영향:** 사용자는 "점검은 정상인데 차단은 멈춤"이라는 모순된 신호를
  받고, 문의 대응이 E-03 이전으로 후퇴한다. 변경·복원 동작은 바뀌지 않는다.
- **코드·테스트 근거:** `verifier.rs:95-99`의 시작시각 거부 분기와
  `target.rs:219-223`의 판정식을 대조했다. 기존 테스트는 `found=false`
  경로만 고정한다.
  (`runtime_report_covers_settings_and_journal_states`,
  `runtime_report_has_no_user_paths`,
  `runtime_report_marks_reflow_residue`)
- **반증 검토 및 보호 장치:** 서명 검증은 `WTD_REVOKE_NONE`이라 네트워크에
  의존하지 않고([서명](crates/qt6-win32/src/signature.rs#L40)), EXE 해시는
  1회성이라 지연이 작다. `verified=false`인 경우는 정확하다(문제는
  `true`의 과장뿐이다).
- **호출 관계 및 영향 범위:** `run_self_check → read_target_status →
  inspect_build` 단일 경로. `--inspect` 출력과 같은 헬퍼를 공유하므로
  `--inspect`와 self-check 사이에는 모순이 없다. 상주
  (`verify_current_build`)하고만 어긋난다.
- **권장 수정 방향:** 둘 중 하나. (a) 필드명을 `inspect_verified`로 바꾸고
  "상주 게이트 판정과 다를 수 있음"을 주석·출력에 명시한다. (b) 판정을
  `verify_current_build` 의미로 통일한다(생성시각은
  `qt6_win32::process_start_time(pid)` 재사용, 실패 시 `verified=false` +
  사유). 판정 로직은 순수 함수로 분리해 단위 테스트한다.
- **회귀 테스트:** 생성시각 0·PID 불일치·서명 없음 조합을 주입한 판정
  매트릭스(입력: 판정 재료, 기대: `verified`와 사유 문자열). 실측 없이
  로직만 고정한다.

### [ISSUE-025] 세션 헤더의 `mode`가 실제 상주 형태와 어긋나고 `once` 분기는 도달할 수 없다

- **위치:** `WatchSession::begin`의 모드 분기.
  [분기](crates/qt6-app/src/commands/watch/session/begin.rs#L56) ·
  [유일 호출자](crates/qt6-app/src/commands/watch/mod.rs#L14) ·
  [진입 조건](crates/qt6-app/src/main.rs#L62)
- **심각도:** Low · **우선순위:** Low
- **신뢰도:** Confirmed (호출 경로)
- **문제 및 발생 조건:** 헤더는 `cli.tray → "tray"`, `cli.watch → "watch"`,
  그 외 `"once"`를 찍는다. 그러나 `begin`은 `run_watch`에서만 호출되고,
  `run_watch` 진입은 `should_enter_tray` 또는 `cli.watch`일 때뿐이다.
  콘솔 없이 `--watch`로 실행하면 `tray_mode=true`인데 헤더는 `"watch"`가
  되며, `"once"` 분기는 도달할 수 없다. `--watch --shadow`(관찰)도
  `"watch"`로 찍힌다.
- **실제 영향:** 로그 1줄의 모드 표기가 실제 상주 형태와 다를 수 있다.
  문의 대응 시 혼동 여지가 있으나 차단·복원 동작에는 영향이 없다.
- **코드·테스트 근거:** `modes.rs:60-62` 진입 조건과
  `begin.rs:56`(`tray_mode = cli.tray || !has_console`)을 대조했다.
  세션 헤더·모드 매핑의 테스트는 없다.
- **반증 검토 및 보호 장치:** `version`·`profile_id`는 정확하고 PII가 없다.
  헤더 추가로 로그 회전·포맷 테스트는 통과한다.
- **호출 관계 및 영향 범위:** `main → run_watch → begin → log_event` 단일
  경로. 로그 파일에 쓰는 22개 호출자와 충돌하지 않는다.
- **권장 수정 방향:** `cli` 플래그 대신 해석된 `tray_mode`와 관찰 여부로
  표기한다(예: `tray` / `watch` / `watch-observe`). 도달 불가 `"once"`
  분기는 제거한다. 매핑은 순수 함수로 분리해
  (`tray_mode`, `shadow`) → 문자열 매핑 테스트를 둔다.
- **회귀 테스트:** 매핑표 입력(`tray` 단독, 콘솔 없음 + `watch`,
  `--watch --shadow`)과 기대 문자열. `begin` 자체는 실행하지 않는다.

### [ISSUE-026] 핀 테스트가 프로파일 파일명을 고정해 교체 시 조용히 무력화된다

- **위치:** `crates/qt6-app/tests/pin_consistency.rs`의 `include_str!` 3건과
  `header_pins` 파서. [테스트](crates/qt6-app/tests/pin_consistency.rs#L28) ·
  [런타임 원천](crates/qt6-app/src/runtime/profile.rs#L27)
- **심각도:** Low (테스트 코드, 런타임 영향 없음) · **우선순위:** Medium
  (가드 무력화는 E-01의 존재 이유와 직결)
- **신뢰도:** Confirmed (구조 대조 + 음성 재현)
- **문제 및 발생 조건:** 테스트와 런타임이 각각
  `profiles/beta-26.9.2.447.json` 파일명을 하드코딩한다. 새 프로파일 추가 +
  `profile.rs`의 `include_str!` 교체 때 테스트 경로를 함께 고치지 않으면,
  테스트는 옛 3원소의 일치를 계속 통과하면서 실제 번들 핀은 무감시가 된다.
  `header_pins`는 5개 매크로 존재만 확인할 뿐 여분 `PIN_*`(오래된 핀 잔재)를
  검사하지 않는다.
- **실제 영향:** 잘못된 핀으로 릴리스해도 테스트가 막지 못한다. 깨진 즉시
  드러나는 종류가 아니라 교체 작업 때 조용히 발생한다.
- **코드·테스트 근거:** 파일명 일치를 대조했고, 1글자 변조 시 실패·원복 시
  통과를 이번 감사에서 직접 실행해 확인했다. 여분 매크로·파일명 불일치에
  대한 테스트는 없다.
- **반증 검토 및 보호 장치:** 파일명 변경·삭제는 컴파일 오류로 loud하게
  드러난다. `protocol_matches_native_header` 같은 인접 가드는 프로토콜
  버전만 본다.
- **호출 관계 및 영향 범위:** 빌드·런타임과 무관한 독립 테스트 타깃.
  `build_native_reflow.ps1`의 헤더 생성 규칙(실험 프로파일 → 5개 매크로)과
  1:1 대응한다.
- **권장 수정 방향:** (a) 테스트가 검사 대상 파일명을 `profile.rs`의
  `include_str!`와 같은 상수·단일 원천에서 읽도록 한다(예: 테스트가
  `profiles/`에서 런타임과 같은 파일을 찾지 못하면 실패). (b) `PIN_*`
  매크로 집합이 정확히 5개임을 검사한다. (c) 변조된 헤더 문자열을 인라인
  픽스처로 주는 파서 단위 음성 테스트를 추가한다(추적 파일 직접 수정 불필요).
- **회귀 테스트:** 인라인 헤더 3종(정상·해시 1글자 변조·여분 매크로 추가)과
  기대 결과(통과·실패·실패). 파일명 원천 불일치 시 실패하는 테스트.

### [ISSUE-027] 공개 증거 요약의 스키마가 고정되지 않았다

- **위치:** `docs/RELEASE.md` §4-1(87~90행), `scripts/new_release.ps1` 92~105행.
- **심각도:** Low · **우선순위:** Low
- **신뢰도:** Confirmed (문서 대조)
- **문제 및 발생 조건:** 문서는 "빌드 버전·SHA-256·판정·타임스탬프만 추린
  요약"을 요구하면서 "기존 공개 증거 형식 재사용"을 함께 지시한다. 기존
  `evidence/public/reflow-2026-10-28.json`은 30여 개 필드를 가진 전체
  기록이라, 재사용 쪽을 따르면 4개 필드 제한과 충돌한다. CI 개인정보
  스캔은 `*.json`을 검사하지만 패턴이 3개 리터럴 경로에 한정돼 필드
  스키마 위반은 잡지 못한다.
- **실제 영향:** 릴리스마다 요약 모양이 달라지거나, 판정에 불필요한 필드가
  섞일 수 있다. 개인정보가 들어가도 스캔이 막지 못할 수 있다.
- **코드·테스트 근거:** 기존 증거 파일의 필드 목록(30개, `target_version`
  포함)과 문서 문구를 대조했다. `new_release.ps1`은
  `$summary.target_version`이 없어도 경고로 넘어가 스키마를 강제하지 않는다.
- **반증 검토 및 보호 장치:** `target_version` 키는 현재 파일에 있어 힌트
  블록이 오늘은 동작한다. 스크립트 구문 검사는 통과했고, 힌트는 차단하지
  않으므로 릴리스를 막지 않는다.
- **호출 관계 및 영향 범위:** 릴리스 절차 문서와 스크립트에만 영향. 제품
  코드·CI 게이트와 무관.
- **권장 수정 방향:** 요약 스키마를 고정한다(필드명·필수 여부,
  예: `evidence_id`, `target_version`, `target_sha256`, `verdict`,
  `observed_at`). `new_release.ps1` 힌트에서 필수 키 부재 시 경고를
  내도록 한다(차단은 그대로 두지 않는다).
- **회귀 테스트:** 스크립트 파서 검사에 스키마 단언을 추가하지는 않고,
  다음 릴리스에서 요약 JSON이 고정 스키마와 일치하는지 리뷰 체크리스트로
  확인한다.

### 12.5 Potential Functional Gaps

| 판정 | 확인 내용 |
| --- | --- |
| Confirmed Gap | **설정 `missing`의 실효 동작 미표시.** 손상 백업이 있으면 기본값이 차단 OFF(관찰 시작)인데 self-check는 `state: missing`만 보고한다. "차단이 왜 안 되는가" 판단에 필요한 한 조각이 빠져 있다. `has_corrupt_backup`相当 판정을 읽기 전용으로 함께 보고하면 해소된다. |
| Confirmed Gap | **E-04 실기 실행·증거 커밋 미수행.** 절차·스크립트 힌트는 있으나 이번 환경(카카오톡 미실행)에서는 NOT_RUN이다. 다음 릴리스에서 `live_reflow_check.ps1` 통과와 요약 커밋이 필요하고, 그때 PASS/NOT_RUN을 기록해야 한다. |
| Likely Gap | **`target.found=true` 분기 미검증.** 대상 검증·서명 경로의 실측은 단위 테스트(`observe_build_reports_self_without_paths` 등 자체 프로세스 대상)만 있고, 실제 `KakaoTalkUI.exe` 대상 `runtime.target` 섹션 출력은 NOT_RUN이다. |
| Likely Gap | **텍스트 모드 `status="…"` 따옴표.** `runtime_reflow: residue status="APPLIED_EXPERIMENT"`의 따옴표는 JSON 값 표시의 잔재다. 기능 문제는 아니나 사람이 읽는 출력에서는 제거하는 편이 낫다. |

### 12.6 Documentation Mismatches

- **계획-코드 불일치 (E-03):** `PROJECT_ENHANCEMENT_PLAN.md` E-03은
  "`observe_build` 재사용"을 요구하지만 실제 구현은 `inspect_build`를
  사용한다. `inspect_build` 쪽이 정보량(해시 일치·서명자 신뢰)이 많아
  기능상 우위이므로, 계획 문서의 문구를 구현에 맞게 고치는 방향이 맞다.
  ISSUE-024의 판정 차이와 같은 뿌리다.
- **요약 범위 서술 충돌:** §12.4 ISSUE-027 참조(4개 필드 vs 기존 형식 재사용).
- **불일치 없음 (확인):** `README.md` 트레이 메뉴 목록에 E-03/E-02 추가가
  없어도 사용자 문구·동작 약속이 바뀌지 않아 문서 갱신 의무(AGENTS.md §5)에
  해당하지 않는다. `RELEASE.md` 92행 "`--self-check`는 항상 종료 코드 0"은
  E-03 이후에도 참이다(종료 코드 변경 없음, 실측). `CLAUDE.md`의 상태 파일
  목록과 E-03이 읽는 파일 집합은 일치한다.
- **`GEMINI.md` 부재:** AGENTS.md 공통 규칙 1항은 `GEMINI.md` 열람을
  지시하지만 파일이 저장소에 없다. 감사 수행에는 지장이 없으나 규칙 문구와
  어긋난다.

### 12.7 Recommended Fix Plan

### 즉시 수정 (다음 작업에서)

1. ISSUE-024: `verified`를 검사 수준 명칭으로 바꾸거나
   `verify_current_build` 의미로 통일하고 순수 함수 + 판정 매트릭스
   테스트를 둔다. 예상 난이도 Low (1개 함수 분리 + 테스트).
2. ISSUE-025: 모드 표기를 해석된 `tray_mode`·관찰 여부 기준으로 바꾸고
   `"once"` 분기를 제거한다. 예상 난이도 Low.

### 안정성 개선

1. ISSUE-026: 프로파일 원천 단일화 + 여분 매크로 검사 + 인라인 음성
   파서 테스트. 예상 난이도 Low.
2. ISSUE-027: 증거 요약 스키마 고정 + 힌트 블록 키 검사. 예상 난이도 Low.
   다음 릴리스에서 E-04 실기 실행·증거 커밋을 수행한다.
3. 설정 `missing` 시 실효 기본값 표시(Confirmed Gap). 예상 난이도 Low.

### 구조 개선 (E-03 관련)

1. 진단 판정(`verified` 등)과 게이트 판정의 의미 차이를 코드 주석·출력에
   고정하고, 트리아지 문서(FAQ Q2-1)에 self-check 해석 가이드를 2~3줄
   추가한다.

의존 순서: ISSUE-024 → 문서 불일치(E-03 계획 문구) 정리. 나머지는 독립적이다.

### 12.8 Test Recommendations

| 유형 | 입력·조건 | 기대 결과 |
| --- | --- | --- |
| Unit | 판정 재료(해시 일치·서명자 신뢰·서명 없음·생성시각 0·PID 불일치) 조합을 순수 판정 함수에 주입한다. | `verified`와 사유가 게이트 판정과 일치한다. ISSUE-024. |
| Unit | 인라인 헤더 문자열 3종(정상·해시 1글자 변조·여분 `PIN_*` 추가)으로 `header_pins` + 일관성 검사를 실행한다. | 통과·실패·실패. 추적 파일을 건드리지 않는다. ISSUE-026. |
| Unit | (`tray_mode`, `shadow`) 조합을 모드 매핑 함수에 주입한다. | `tray`/`watch`/`watch-observe` 문자열. 도달 불가 분기 없음. ISSUE-025. |
| Integration | 손상 설정·항목 포함 저널·잔재 상태 픽스처에서 실제 `--self-check --json`을 실행한다. | 필드 값 일치 + 실행 전후 바이트 동일 + `.bak` 없음. E-03 (이번 감사에서 수동 수행, 고정 권장). |
| E2E | 카카오톡 실행 중 `--self-check --json`을 실행한다. | `target.found=true` 섹션의 판정이 상주 게이트 판정과 일치한다. NOT_RUN → 다음 실기 시 수행. |
| E2E | 다음 릴리스에서 `live_reflow_check.ps1`을 실행하고 요약 JSON을 커밋한다. | 고정 스키마 일치 + 개인정보 스캔 통과. E-04. |
| Platform-specific | ARM64 머신의 x86_64 에뮬레이션 실행은 이번 감사와 동일 조건이다. 네이티브 변경이 없으므로 재빌드 불필요를 기록한다. | 게이트 결과의 실행 조건 명시. |

### 12.9 Final Assessment

| 항목 | 평가 | 근거 |
| --- | --- | --- |
| Functional Correctness | Acceptable | 네 기능 모두 의도대로 동작함을 테스트·실측으로 확인했다. 진단 1개(ISSUE-024)의 판정 라벨이 게이트보다 관대하다. |
| Runtime Stability | Acceptable | 새 쓰기 경로 없음. 로그 1줄 추가로 회전·포맷 테스트 통과. 상주·복원 경로 미변경. |
| Data Integrity | Acceptable | 손상 픽스처 실측에서 바이트 불변·격리 없음 확인. 저널·설정 원자 저장과 상충하지 않는다. |
| Error Resilience | Acceptable | 판정 재료 부재·손상 시 `missing`·`unreadable`·`NOT_FOUND`로 닫히고 종료 코드 0을 유지한다. |
| Cross-platform Robustness | Acceptable | 비 Windows 분기(`epoch` 폴백, `unavailable`)가 컴파일·동작 수준에서 분리된다. 비 Windows 실행은 NOT_RUN(제품 범위 외). |
| Test Confidence | Needs Work | 양성·음성(E-01)·읽기 전용(E-03)·형식(E-02)이 고정됐으나, 판정 매트릭스·모드 매핑·인라인 음성·실기 분기가 비어 있다. |

실제로 먼저 수정할 세 문제는 **self-check `verified` 판정 통일(ISSUE-024)**,
**핀 테스트 원천 단일화와 인라인 음성 테스트(ISSUE-026)**,
**다음 릴리스 E-04 실기 실행·증거 커밋(절차)**이다.

### 12.10 Remediation (후속 조치)

§12.4·§12.7·§12.8의 제안을 작업 트리에 반영했다 (E-04 실기 실행 제외).
필수 게이트 3종(`cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace`)을 직접 실행해 통과를 확인했다.
`update::http::tests::real_http_retries_503_and_rejects_404`가 전체 실행에서
2회 실패했으나, 깨끗한 트리 1회·수정 트리 단독 3회 재실행에서 모두 통과해
환경성 flake(루프백 일시 거부, os error 10061)로 판단했다. 제품 코드와
무관함은 깨끗한 트리 재현으로 확인했다.

| 이슈 | 조치와 회귀 검증 |
| --- | --- |
| ISSUE-024 | `verified`를 `verify_current_build` 의미로 통일하고 `process_start_known`을 추가했다. 세부 재료는 `inspect_build` 그대로 둔다. `verify_current_build`의 죽은 PID 거부를 테스트로 고정했다. 판정 매트릭스는 `TargetVerifier::verify`의 기존 테스트(`verify_rejects_zero_process_start` 등)가 이미 다룬다. |
| ISSUE-025 | `session_mode_label(tray_mode, shadow)` 순수 함수를 `policy.rs`에 두고 `begin`의 도달 불가 `"once"` 분기를 제거했다. 콘솔 없는 `--watch`는 `"tray"`, `--watch --shadow`는 `"watch-observe"`로 찍힌다. 매핑표 테스트를 고정했다. |
| ISSUE-026 | 테스트가 `profile.rs`의 `include_str!`에서 파일명을 읽어 단일 원천을 강제한다. `PIN_*` 정확히 5개 검사를 추가하고, 실제 헤더 1글자 변조·여분 매크로의 인라인 음성 테스트를 고정했다. |
| ISSUE-027 | 요약 스키마 5개 필드(`evidence_id`, `target_version`, `target_sha256`, `verdict`, `observed_at`)를 문서에 고정하고, `new_release.ps1` 힌트에서 키 부재 시 경고를 낸다(차단 없음). |
| Confirmed Gap (설정 `missing`) | `has_corrupt_backup`을 공개 읽기 전용 함수로 노출하고, `missing`일 때 실효 시작값 `effective_blocking_enabled`을 보고한다. 백업 유무 두 경우를 테스트로 고정했다. 텍스트 출력의 `status="…"` 따옴표도 제거했다. |
| 문서 | `README.md` FAQ Q2-1에 `--self-check` 해석 가이드 2줄을 추가했다. `PROJECT_ENHANCEMENT_PLAN.md` E-03의 `observe_build` 문구를 `inspect_build` + 게이트 통일로 고쳤다. |
| E2E 고정 | 격리 APPDATA 픽스처로 실제 `--self-check --json`을 실행하는 통합 테스트를 `profile_cli.rs`에 고정했다(필드·바이트 불변·격리 없음·PII 없음). |

남은 NOT_RUN: `target.found=true` 실측(카카오톡 필요), E-04 실기 실행·
새 스키마 요약 커밋(다음 릴리스). `target_version` 키가 없는 구 증거 파일이
있으면 `new_release.ps1`이 경고를 내므로, 다음 릴리스에서 새 스키마 요약을
커밋하면 해소된다.

## 13. Follow-up Audit — b39dcf3 후속 조치 검증 + 실기 카카오톡 환경 감사

기준 리비전 `b39dcf3` (이번 세션에서 `64bd2d3` → `b39dcf3` fast-forward 풀).
풀 내용 13개 파일 +1029/-10은 §12.10 후속 조치 커밋
("self-check 판정 통일·핀 테스트 강화·증거 스키마 고정")과 일치한다.
제품 코드는 수정하지 않았고, 검증은 읽기 전용 실행(기존 테스트, 격리
`%TEMP%` 픽스처, 읽기 전용 `--self-check`, 파서 검사)과 코드 대조로만 수행했다.
신규 이슈 번호는 ISSUE-028부터 잇는다. P0(즉시 수정 결함)은 이번 범위에서
확인되지 않았다.

### 13.1 Executive Summary

**전체 위험도: Low.** 후속 조치(ISSUE-024~027)는 HEAD 코드·테스트·실측으로
모두 반영을 확인했다. 새 확인 이슈는 테스트 격리 1건(ISSUE-028, Low)과
흡수 체인이 있는 약한 경로 2건(ISSUE-029·030, Low)뿐이다. 데이터 손상
가능성은 확인되지 않았다.

| 먼저 볼 문제 | 사용자 영향 |
| --- | --- |
| [ISSUE-028](#issue-028-자가점검-e2e-테스트가-실행-중인-카카오톡이-있는-호스트에서-실패한다) | 카카오톡이 켜진 개발자 PC에서 테스트 1건이 실패한다. 제품 동작 영향 없음. |
| [ISSUE-029](#issue-029-단발-적용이-검증과-적용-사이에-프로세스-시작시각을-다시-조회한다) | 검증 시점과 다른 세대에 은닉을 시도할 수 있으나 다층 펜스가 흡수한다. |
| [ISSUE-030](#issue-030-타깃-재시작-시-구세대-헬퍼-복원-실패가-조용히-초기화된다) | 재시작 순간의 복원 미확인이 일시적으로 과소 보고된다. 다음 라운드 잔재 게이트와 종료 판정이 흡수한다. |

실측 성과: 실제 카카오톡 실행 중 읽기 전용 `--self-check --json`을 실행해
`target.found=true` 분기를 처음 관측했다(§12까지 NOT_RUN). 실행 중 빌드는
프로파일 핀(`3D9D…`, 26.9.2.447)과 해시가 다르나(`0e9c…`) 신뢰 서명자로
`verified=true`가 되어, 카카오톡 자체 업데이트 뒤에도 차단이 이어지는
서명 신뢰 설계가 실기에서 동작함을 확인했다.

### 13.2 Project Understanding (이번 범위 증분)

- `b39dcf3`은 E-01~E-04 후속 조치만 담고 실행 흐름 변경은 없다.
  `main → run_watch → begin → round → teardown`, 단발 `apply/restore`,
  `stop → stop_running_watcher`, 업데이트 `check → stage → stop watcher →
  helper swap → readiness` 사슬은 §2·§12.2와 동일하다.
- 상태 저장소는 그대로다 (`qt6_settings.json`, `restore_journal.json`,
  `watch-stop.request`, `watch-exit.result`, `reflow-runtime/`).
  DB·SQL·마이그레이션·서버 캐시는 이번 범위에도 없다.

### 13.3 Audit Coverage & Limitations

- 읽은 문서: `README.md`, `AGENTS.md`, `CLAUDE.md`, `QT6_QUALITY_GATES.md`,
  `docs/RELEASE.md`, `Cargo.toml`·`rust-toolchain.toml`, `.github/workflows/ci.yml`,
  `update.json`은 테스트 경유로만 확인했다. `GEMINI.md`는 여전히 저장소에 없어
  읽지 못했다 (AGENTS.md 공통 규칙 1항과 어긋남, 감사 지장 없음).
- CodeGraph CLI를 `sync`으로 최신화한 뒤(8개 파일 변경 반영, +122 노드:
  전체 135 파일·1908 노드·6085 엣지) `run_watch → teardown`,
  `stop_with_budget → summarize_exit → read_exit_result`,
  `register_login_startup_with_mode → try_update → load`,
  `Engine::apply/restore/prepare_generation` 호출 사슬을 조회하고
  `muse.read_file` 전문으로 교차 확인했다. 그래프 생략분(Rust↔헬퍼,
  파일 IPC, Win32 반환값)은 분기를 직접 읽었다.
- 핵심 흐름 추적: `--self-check → runtime_report → (discover_target_pid →
  inspect_build + verify_current_build, 설정·저널 순수 읽기)`와
  `begin → readiness 신호 → round → teardown → summarize_exit`을 코드로
  전수 추적했다.
- 직접 실행한 검증 (제품 코드 무변경):
  - `cargo test --workspace --no-fail-fast`: 287건 통과·1건 실패.
    내역은 `qt6-app` lib 65·bin 63·`pin_consistency` 3·`profile_cli` 6+1실패,
    `qt6-core` 3+2+17, `qt6-engine` 2+`safety` 31+`verifier` 7,
    `qt6-updater` 12+2+32, `qt6-win32` 32+5+5. 실패 1건은 ISSUE-028로 분리했고,
    §12.10의 `real_http` flake는 3회 전수 실행에서 재현되지 않았다.
  - `cargo fmt --all -- --check` 통과, `cargo clippy --workspace --all-targets --
    -D warnings` 통과, CI와 같은 PowerShell 파서 검사 오류 0건.
  - 실제 카카오톡 실행 중(`KakaoTalkUI.exe` pid 27324, 상주 인스턴스 pid 7096이
    `APPLIED_EXPERIMENT` 유지) 읽기 전용 `--self-check --json` 1회 실행.
    자널·설정 쓰기 없음은 코드 경로(읽기 전용 `read_*`, 저장 호출 없음)로
    확인했고, 격리 APPDATA 전후 비교는 수행하지 않았다.
  - `committed_update_json_verifies_against_embedded_key` 통과로 커밋된
    `update.json`의 서명·URL pin·버전 순서를 확인했다.
- 미확인 영역(NOT_RUN): 실기 적용·재등장·복원·강제 종료(사용자 상주 인스턴스가
  점유 중이라 중단·조작 금지), Windows 10·다중 세션, 운영 GitHub 릴리스
  다운로드·교체, ARM64 네이티브 빌드, `sign_update` 예제(이번 풀 변경 없음),
  E-04 `live_reflow_check.ps1`(상주 중지 선행 조건이라 미실행). Linux/macOS는
  제품 범위 외다. 합성 근거로 실기 `PASS`·`SUPPORTED_SPOT`을 주장하지 않는다.

### 13.4 Findings

### [ISSUE-028] 자가점검 E2E 테스트가 실행 중인 카카오톡이 있는 호스트에서 실패한다

- **위치:** `crates/qt6-app/tests/profile_cli.rs:64`
  (`self_check_runtime_reports_fixtures_without_writing`).
- **심각도:** Low (테스트 코드, 런타임 영향 없음) · **우선순위:** Medium
  (빨간 스위트가 가리는 회귀 신호가 비용이다)
- **신뢰도:** Confirmed (전수 실행 3회에서 동일 실패 + 프로세스 대조)
- **문제 및 발생 조건:** 테스트가 `report["runtime"]["target"]["found"] == false`를
  단정한다. 감사 호스트에서 실제 `KakaoTalkUI.exe`(pid 27324)가 실행 중이라
  `found=true`가 되어 `assert_eq!`가 실패했다. 격리 APPDATA와 손상 픽스처는
  정상인데도 대상 실측이 테스트 가정을 깬다.
- **실제 영향:** 제품 동작 영향 없음. CI(`windows-latest`, 카카오톡 없음)에서는
  통과하므로 릴리스 게이트는 막지 않는다. 카카오톡이 켜진 개발자·검증 PC에서만
  스위트가 빨갛게 된다. 실패 지점이 64행이라 이후의 바이트 불변·격리 없음
  단언(77~84행)은 이 환경에서 실행되지 않았다.
- **코드·테스트 근거:** `read_target_status`(`self_check.rs:101`)는
  `discover_target_pid` 실측을 그대로 보고한다. 실패 출력
  `left: Bool(true), right: false`와 `Get-Process`의 `KakaoTalkUI` 존재가
  일치한다.
- **반증 검토 및 보호 장치:** 같은 파일의 나머지 6건(프로파일 폴백 거부,
  readiness 미승인, 격리 조회)은 이 호스트에서도 통과한다. 테스트가 제품
  경로를 쓰지 않음(격리 APPDATA·픽스처 뮤텍스)은 유지된다.
- **호출 관계 및 영향 범위:** 테스트 전용. 제품 호출자 없음.
- **권장 수정 방향:** `found=false` 단정을 조건부로 바꾼다. (a) 대상이 있으면
  해당 케이스를 스킵하고, (b) 가능하면 `found=true`일 때 `target_pid`·
  `verified`·`process_start_known` 필드 스키마와 PII 부재를 검증하는 분기로
  둔다. 어느 쪽이든 "쓰기 없음" 단언은 대상 유무와 무관하게 먼저 실행되게
  순서를 바꾼다.
- **회귀 테스트:** 입력(격리 APPDATA + 카카오톡 실행/미실행 두 조건)과 기대
  결과(미실행: 현행 7개 단언 전부 통과 / 실행: 스킵 또는 found 분기 스키마
  검증 + 바이트 불변 단언 통과). CI 머신 조건을 가정하지 않는다.

### [ISSUE-029] 단발 적용이 검증과 적용 사이에 프로세스 시작시각을 다시 조회한다

- **위치:** `crates/qt6-app/src/commands/apply.rs:33` 검증,
  `:54` 시작시각 재조회 → `prepare_generation`·`Engine::apply` 사용.
  [단발 적용](crates/qt6-app/src/commands/apply.rs#L33)
- **심각도:** Low · **우선순위:** Low
- **신뢰도:** Likely (호출 경로 확정, 실기 재현 없음)
- **문제 및 발생 조건:** `verify_current_build(pid)`가 내부에서 조회한
  시작시각과, 이후 `process_start_time(pid)`로 다시 읽은 `start`가 서로 다른
  조회다. 두 조회 사이에 프로세스가 재시작·PID가 재사용되면 검증은 구세대에,
  은닉·저널 바인딩은 신세대에 걸린다.
- **실제 영향:** 희박하다. 은닉 전 `window_pid == target_pid` 확인
  (`state.rs:320`), 저널 기록 후 스탬프·클래스·소유자 재확인
  (`state.rs:365-376`), 스냅샷 자체의 PID 필터가 같은 층에 있어 검증 세대가
  아닌 창은 `HandleReuseFence`·`NotOwned`로 걸러진다. 잘못된 은닉이 실제로
  일어나는 경우는 확인되지 않았다.
- **코드·테스트 근거:** `target.rs:124-130`의 검증 내부 조회와 `apply.rs:54`의
  재조회가 서로 다른 호출이다. `verifier.rs:95-99`의 시작시각 거부는 검증
  시점에만 효력이 있다.
- **반증 검토 및 보호 장치:** 상주 경로(`lifecycle.rs:97-151`)는 추적값과
  관측값을 `same_known_generation`으로 대조하고(ISSUE-012 조치), 단발 경로도
  `prepare_generation`이 구세대 항목을 퇴역시킨다.
- **호출 관계 및 영향 범위:** `--apply` 단일 경로. `--watch`·복원·업데이트와
  무관.
- **권장 수정 방향:** 시작시각을 1회만 조회해 검증·준비·적용에 공유하고,
  사용 직전 변경이 감지되면 전체 검증을 다시 한다. `Engine` 레벨에서는
  `start`를 인자로 받으므로 FakeWin32 세대 교체 테스트로 고정할 수 있다.
- **회귀 테스트:** 시작시각이 조회 사이에 바뀌는 주입 조건에서 적용이
  거부되고 저널에 신세대 바인딩이 남지 않는 케이스.

### [ISSUE-030] 타깃 재시작 시 구세대 헬퍼 복원 실패가 조용히 초기화된다

- **위치:** `crates/qt6-app/src/commands/watch/session/lifecycle.rs:146`
  (`let _ = self.stop_reflow();`) + `:149` (`self.layout_error = None;`).
  [재탐색](crates/qt6-app/src/commands/watch/session/lifecycle.rs#L94)
- **심각도:** Low · **우선순위:** Low
- **신뢰도:** Likely (호출 경로 확정, 실기 재현 없음)
- **문제 및 발생 조건:** `refresh_target_on_restart`에서 타깃이 바뀌면 구세대
  헬퍼 정지(`stop_reflow`)의 오류를 버리고 `layout_error`를 `None`으로
  지운다. 구세대 복원 미확인이 이 순간 보고에서 사라진다.
- **실제 영향:** 일시적 과소 보고에 그친다. 다음 라운드의 잔재 게이트
  (`reflow_step.rs:50-60`)가 `APPLIED_EXPERIMENT` 잔재를 잡아
  "카카오톡을 재시작하세요"로 전환하고, 종료 시 `confirm_restore`가 최종
  판정한다. 사용자가 복원 실패를 영영 모르게 되는 경로는 없다.
- **코드·테스트 근거:** `stop_with_budget`은 복원 미확인 시 `Err`를 돌려준다
  (`runtime.rs:205-249`). `refresh`는 이 값을 `layout_error`에 합치지 않는다.
  반면 `record_reflow_failure`(`reflow_step.rs:138-139`)는 같은 오류를
  `layout_error`에 남긴다. 비대칭이다.
- **반증 검토 및 보호 장치:** 구 프로세스가 죽으면 그 창은 함께 사라지므로
  구세대 미복원의 실해는 제한적이다. `prune_superseded_stale_state`가 세대
  종료 증거가 있을 때 잔재 파일을 정리한다.
- **호출 관계 및 영향 범위:** 상주 재탐색 경로만. 단발·종료·업데이트와 무관.
- **권장 수정 방향:** 둘 중 하나. (a) `stop` 오류를 `layout_error`에 합치고
  재검증 성공 때만 지운다. (b) 현행 흡수 체인(잔재 게이트 → 종료 confirm)을
  주석으로 고정하고 의도적 무시임을 명시한다.
- **회귀 테스트:** 재시작 주입 + `stop` 실패 조건에서 `layout_error` 유지(또는
  명시적 초기화 사유)와 잔재 게이트 발동을 확인하는 케이스.

#### §12.10 조치의 HEAD 반영 확인 (ISSUE-024~027)

| 이슈 | HEAD 확인 결과 |
| --- | --- |
| ISSUE-024 | 반영 확인. `verified`가 `verify_current_build` 의미로 통일됐고
(`self_check.rs:117`) `process_start_known`이 추가됐다(`:118`).
`full_verify_rejects_dead_pid` 통과. live 실측도 일치한다
(`verified=true`, `process_start_known=true`, 아래 실측 JSON). |
| ISSUE-025 | 반영 확인. `session_mode_label(tray_mode, shadow)` 순수 함수
(`policy.rs:25`)를 `begin`이 사용하고(`begin.rs:65`) 도달 불가 `"once"`
분기가 없다. 매핑 테스트 통과. |
| ISSUE-026 | 반영 확인. `bundled_profile_path()`가 `profile.rs`의 `include_str!`에서
파일명을 읽는다. `profile.rs`에 `include_str!`는 1건뿐이라 오늘은 단일
원천이 성립한다. `pin_consistency` 3건 통과. 나머지 2건의 하드코딩 경로는
파일명 변경 시 컴파일 오류로 loud하게 드러난다. |
| ISSUE-027 | 반영 확인. `RELEASE.md` §4-1에 5개 키 스키마 고정,
`new_release.ps1`에 키 부재 경고. `evidence/public`에는 구 스키마 파일
2건만 있어 경고 조건이 유지된다(E-04 NOT_RUN과 정합). |
| 설정 `missing` Gap | 반영 확인. `effective_blocking_enabled` 보고 + 따옴표 제거 +
2건 테스트 통과. |
| 문서 | 반영 확인. README FAQ Q2-1의 4개 `runtime_*` 항목과 출력 코드 일치,
`PROJECT_ENHANCEMENT_PLAN.md` E-03 문구 수정은 계획 문서라 이번 diff 범위
밖이지만 코드(`inspect_build` + 게이트 통일)와 서술이 정합하다. |
| E2E 고정 | 반영 확인. `profile_cli` 6건 통과(1건은 ISSUE-028로 분리). |

### 13.5 Potential Functional Gaps

| 판정 | 확인 내용 |
| --- | --- |
| 해소 (일부) | **`target.found=true` 자가점검 읽기 분기.** §12까지 NOT_RUN이었으나
이번에 live 실측으로 해소했다. 아래 실측 JSON 참조. 상주 적용 분기
(`verify_current_build → ensure_running → helper apply`)는 기존 사용자
상주가 점유 중이라 중단·조작이 금지되어 NOT_RUN을 유지한다. |
| Resolved (2026-12-15) | **E-04 실기 실행·새 스키마 증거 커밋 수행.** live 카카오톡
26.10.0.492에서 `live_reflow_check.ps1` 통과(`passed: true`, 은닉·확장
+126px·재등장 강제·복원 전부 확인). `--self-check`로 서명 신뢰를 먼저
확인한 뒤 live 이미지 핀(`-PinExe`/`-PinQt`, 상주 차단기와 같은 값)을
넘겼다. 5개 키 요약 `evidence/public/reflow-2026-12-15.json`
(`HIDDEN_CLEAN`)을 커밋한다. |
| Likely Gap | **프로파일 핀 현행화.** 실행 중 카카오톡 해시(`0e9c…`)가 번들 핀
(`3D9D…`, 26.9.2.447)과 다르다. 서명 신뢰(`Kakao Corp.`)로 흡수 중이라
오늘은 차단이 이어지나, 서명자 변경·서명 검증 실패 시 관찰 정지로 이어질
수 있다. `docs/PROFILE_UPDATE.md` 플레이북의 다음 카카오톡 업데이트 대응
관찰이 필요하다. |
| Likely Gap | **2개 이상 실행 시 첫 PID만 관리.** 코드는 첫 번째 PID만 잡고
(`target.rs:7-13`) 트레이에 알린다. 실사용 다중 실행의 동작은 NOT_RUN이다. |

live 실측 (`--self-check --json`, 읽기 전용, 2026-12-15 KST, 호스트 실행 중):

```json
{"target": {"exe_file_name": "KakaoTalkUI.exe", "found": true, "hash_match": false,
"observed_sha256": "0e9cfd9388c5e023b1e3844b8e68de5d4ca923c2a60660b2a2470c0089dbd180",
"process_start_known": true, "signer_trusted": true, "target_pid": 27324, "verified": true},
"reflow": {"residue": true, "status": "APPLIED_EXPERIMENT", "session": "7096-…"},
"settings": {"blocking_enabled": true, "state": "ok", "watch_on_startup": true},
"journal": {"pending_entries": 0, "state": "ok"}}
```

`target_processes`는 1, `startup_state`는 `stale`(실행 바이너리가 디버그 빌드라
등록 경로와 다름 — 예상된 표시), 출력에 전체 경로·사용자명 없음(PII 없음)을
확인했다. `reflow` 잔재는 사용자 상주 인스턴스(pid 7096)의 정상 유지 상태로,
복원 실패 잔재가 아니다.

### 13.6 Documentation Mismatches

- **불일치 해소 확인:** E-03 계획 문구(`inspect_build` + 게이트 통일),
  `RELEASE.md` 요약 스키마 5개 키, README FAQ Q2-1의 `runtime_*` 4개 항목은
  모두 HEAD 구현과 일치한다. `RELEASE.md` 92행 "`--self-check`는 항상 종료
  코드 0"도 E-03 이후 참이다(종료 코드 변경 없음).
- **불일치 아님 (확인):** README의 "26.10.0.492 정상 동작" 서술과 프로파일 핀
  26.9.2.447의 차이는 서명 신뢰 설계로 흡수되며 live 실측과 정합한다.
  핀 현행화는 문서 오류가 아니라 §13.5의 Likely Gap이다.
- **잔여 불일치:** `GEMINI.md` 부재. AGENTS.md 공통 규칙 1항은 `GEMINI.md`
  열람을 지시하지만 파일이 저장소에 없다. 감사 수행 지장은 없으나 규칙 문구와
  어긋난다.

### 13.7 Recommended Fix Plan

### 즉시 수정 (다음 작업에서)

1. ISSUE-028: 대상 유무 조건부 단언 + "쓰기 없음" 단언 우선 이동.
   예상 난이도 Low (테스트 1건 수정).
2. ISSUE-029: 시작시각 1회 조회 공유 + 변경 시 재검증.
   예상 난이도 Low (조회 위치 이동 + FakeWin32 세대 교체 테스트).

### 안정성 개선

1. ISSUE-030: `layout_error` 합치기 또는 흡수 체인 주석 고정.
   예상 난이도 Low.
2. E-04 실기 실행·새 스키마 요약 커밋 → 수행 완료 (2026-12-15,
   `reflow-2026-12-15.json`, `HIDDEN_CLEAN`).
3. 프로파일 핀 현행화 관찰(Likely Gap). `PROFILE_UPDATE.md` 절차대로 다음
   카카오톡 업데이트 때 핀 교체 여부를 판정한다.

의존 순서: ISSUE-028 → E-04 실기(빨간 스위트가 실기 신뢰도를 가리므로).
ISSUE-029·030은 독립적이다.

### 13.8 Test Recommendations

| 유형 | 입력·조건 | 기대 결과 |
| --- | --- | --- |
| Integration | 격리 APPDATA 자가점검을 카카오톡 실행/미실행 두 조건에서 실행한다. | 미실행: 현행 단언 전부 통과. 실행: 스킵 또는 found 분기 스키마 + 바이트 불변 통과. ISSUE-028. |
| Unit | 시작시각 교체 주입 + 단발 적용. | 적용 거부 + 신세대 바인딩 없음. ISSUE-029. |
| Unit | 재시작 주입 + `stop` 실패 조건. | `layout_error` 유지(또는 명시 초기화)와 잔재 게이트 발동. ISSUE-030. |
| E2E | 카카오톡 실행 중 `--self-check --json`. | 이번 감사에서 수동 수행, 고정 권장. `found=true` 필드·PII 부재. |
| E2E | 2026-12-15 `live_reflow_check.ps1` + 요약 JSON 커밋. | 고정 스키마 일치 + 개인정보 스캔 통과. E-04 PASS. |
| Platform-specific | Windows 10·다중 세션·2중 실행. | NOT_RUN 유지. 실기 가능 시 첫 PID 관리·트레이 안내 확인. |

### 13.9 Final Assessment

| 항목 | 평가 | 근거 |
| --- | --- | --- |
| Functional Correctness | Acceptable | 후속 조치 4건이 코드·테스트·실측으로 반영됐다. 새 확인 이슈 3건은
모두 Low이며 흡수 체인 또는 테스트 격리 문제다. |
| Runtime Stability | Acceptable | 새 쓰기 경로 없음. 상주·복원·종료·업데이트 경로는 이번 풀에서
불변이다. 전수 테스트 287건 통과, fmt·clippy 통과. |
| Data Integrity | Acceptable | 저널·설정 원자 저장과 손상 격리(ISSUE-016·019 조치)가 HEAD에 유지된다.
`--self-check` 읽기 전용은 코드 경로로 확인했다. |
| Error Resilience | Acceptable | 미검증 빌드 관찰 전환, 잔재 게이트, 종료 confirm, 업데이트 실패 시
상주 재실행이 코드에 있다. ISSUE-030의 과소 보고는 일시적이다. |
| Cross-platform Robustness | Acceptable | 비 Windows 분기(종료 코드 2, epoch 폴백)가 컴파일·동작 수준에서
분리된다. 비 Windows 실행은 제품 범위 외(NOT_RUN). |
| Test Confidence | Needs Work | ISSUE-028이 호스트 종속 실패를 드러냈다. 판정 매트릭스·모드 매핑·
인라인 음성은 §12.10에서 고정됐으나, found 분기 조건부·시작시각 교체·
stop 실패 주입이 비어 있다. |

실제로 먼저 수정할 세 문제는 **자가점검 E2E 호스트 종속(ISSUE-028)**,
**다음 릴리스 E-04 실기 실행·증거 커밋(절차)**,
**단발 적용 verify-then-act 단일화(ISSUE-029)**이다.

§13 후속 조치의 구현 기록은 §13.10에 둔다.

### 13.10 Remediation (조치 기록)

§13.7 중 코드 조치가 가능한 3건을 작업 트리에 반영했다 (커밋·푸시 안 함).
E-04 실기와 핀 현행화는 다음 릴리스 절차·관찰 항목으로 남긴다.

| 이슈 | 조치와 회귀 검증 |
| --- | --- |
| ISSUE-028 | `profile_cli.rs`의 자가점검 E2E를 고쳤다. 대상 무관 단언(설정·저널·잔재·
바이트 불변·격리 없음)을 먼저 두고, `found` 분기는 미실행 시 부재 단언·
실행 중이면 식별자·판정 필드 스키마 검증으로 나눈다. live 카카오톡 실행 중
호스트에서 `profile_cli` 7건 전부 통과했다. |
| ISSUE-029 | `ObservedTarget` 1회 관측 스냅샷을 도입했다
(`target.rs`: `observe_target_for_verify` + `verify_observed_build`).
`verify_current_build`는 같은 스냅샷을 쓰는 위임으로 바꿨고(동작 동일:
해시 읽기 실패는 기존대로 빈 값), `--apply`는 검증과 준비·적용에 같은
`process_start`를 공유한다. 신규 테스트 3건(죽은 PID 거부·스냅샷 자체
일관성·시작시각 0 거부)을 고정했다. |
| ISSUE-030 | 재식별 시 `layout_error`를 `reidentified_layout_error(stop 결과)`로 둔다
(`lifecycle.rs`). 구세대 정지 실패는 다음 정리 성공 때까지 보고되고,
성공이면 새 세대는 깨끗하게 시작한다 (`plan.rs:74` 메뉴 경로와 같은 규칙).
순수 함수 전이 테스트를 고정했다. 전체 재식별 경로는 live 프로세스에 손을
대지 않고는 구동할 수 없어 코드 리뷰로 확인했음을 기록한다. 사용자 문구
영향: 재시작 직후 툴팁·상태에 복원 오류가 남을 수 있으나 다음 정리 성공 시
해소되며, README의 약속 문구 변경은 없다. |

게이트 (Windows x64, live 카카오톡 실행 중): `cargo test --workspace
--no-fail-fast` 292건 통과·0건 실패, `cargo fmt --all -- --check` 통과,
`cargo clippy --workspace --all-targets -- -D warnings` 통과. 사용자 상주
인스턴스(pid 7096)는 작업 전후로 정상 실행 중임을 확인했다 (중단·조작 없음).
E-04 실기·증거 커밋은 별도 수행했다 (2026-12-15 PASS,
`evidence/public/reflow-2026-12-15.json`). `sign_update` 예제 4건 통과.
프로파일 핀 현행화는 관찰 항목으로 남긴다
(플레이북 §1 정상 케이스: 서명 유지 + 구조 불변이면 손대지 않음).

릴리스: `v0.1.14` 게시 완료
([릴리스](https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases/tag/v0.1.14)).
게시 중 `new_release.ps1`의 `git push` 단계가 git의 stderr 진행 출력을
실패로 오판해 중단됐으나 태그는 정상 반영됐고, 수동 게시 경로로 초안 생성·
공개·공개 다운로드 해시 대조까지 마쳤다. 같은 stderr/`Stop` 패턴을
`new_release.ps1` 게시 블록·`release_validation.ps1`·
`test_release_validation.ps1` 픽스처 준비에 동일 패턴으로 수정했고,
픽스처 스위트 PASS를 확인했다 (원인: 기기 `core.autocrlf=true`).
