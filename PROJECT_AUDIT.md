# Project Audit

- 감사 일자: 2026-11-03 (Asia/Seoul)
- 대상: 현재 체크아웃 `fix/audit-2026-11-02` @ `596d268` / workspace v0.1.8의 작업 트리
- 시작 시 기존 변경: `native/reflow/profile_pins.h`. 이 파일은 감사자가 수정하지 않았다. 따라서 HEAD만이 아니라 현재 디스크 내용을 기준으로 판단한다.
- 결과: **High 1건(Likely), Medium 3건(Confirmed)**. Critical은 확인하지 못했다.
- 감사 범위의 코드·설정·의존성은 수정하지 않았다. 기존 감사 문서는 이번 스냅샷 기준 보고서로 갱신했다. 테스트 빌드 산출물은 `target/`에만 생성했다. 브랜치 변경·커밋·푸시는 하지 않았다.

추가 범위: [릴리스·업데이트 입력 감사 및 수정](docs/PROJECT_AUDIT_RELEASE.md) — 2026-11-03, Medium 2건·Low 1건 조치.

추가 범위: [프로파일·관찰 경계 최종 점검 및 수정](docs/PROJECT_AUDIT_OBSERVATION.md) — 2026-11-03.

## 0. Remediation Status — 2026-11-03

아래 1~9절은 감사 당시 스냅샷의 근거 기록이다. 후속 수정은 `main`에서 진행했으며, 현재 상태·회귀 검증·미실행 환경은 [조치 및 검증 기록](docs/AUDIT_REMEDIATION.md)을 기준으로 확인한다.

| 감사 항목 | 후속 조치 |
| --- | --- |
| ISSUE-001 | 원격 스레드 종료 확인 전에 DLL 경로 버퍼를 해제하지 않는다. 실제 Windows 스레드/메모리 fixture로 timeout 이후 인자 수명을 검증 |
| ISSUE-002 | 상태 전이 후 최종 적용 계획을 계산하고 레거시 실행 직전 중단 상태를 재확인. 검증 실패 라운드 회귀 테스트 추가 |
| ISSUE-003 | PID/start 외 클래스·owner와 OS 창 인스턴스 표식을 확인. 같은 클래스의 재사용 HWND도 거부. 구버전 표식 없는 기록은 fail-closed |
| ISSUE-004 | blocking 타깃 대기를 공통 이벤트 루프로 통합. 대기 중 tray retry·설정·업데이트·종료 처리 유지 |
| 기능 공백 | 설정 read-modify-write 직렬화·sync_all·실패 표시, 저널 저장 실패 후 복원/중단, 세션 초기화 후 update readiness, native 부분 적용/복원 검증 보완 |
| 구조·문서 | 메뉴 순서·중복 토글 보존, 검증기/시각/설치/원격 대기 주입, native fixture·번들 정합·release build CI, 품질 정책/README/toolchain 설명 수정 |

코드 변경과 자동 검증은 완료했다. 실제 카카오톡 E2E, DPI/다중 모니터, OS 종료, 장시간 부하 및 실제 GitHub 설치는 **NOT_RUN**이며, 이를 통과한 것으로 간주하지 않는다. GitHub 원격 조회는 계정 정지 사유의 HTTP 403으로 거부되어 원격 CI 실행 여부를 확인하지 못했다.

## 0.1 구조 리팩토링 기록 — 2026-11-03

아래 1~9절의 스냅샷 근거(파일명·줄 번호)는 감사 당시 기준이므로 그대로 둔다.
2026-11-03 SOLID 분할로 대형 모듈 6개를 책임별 폴더로 나눴다. 로직 변경은
없고, 기존 공개 경로(`reflow::X`, `round::X`, `session::X`, `staging::X`,
`qt6_updater::X`, `real::RealWin32` 등)는 퍼사드 재수출로 유지된다:

- `crates/qt6-app/src/reflow.rs` → `reflow/` (`protocol`·`state`·`diagnosis`·`retry`·`runtime`)
- `crates/qt6-app/src/commands/watch/round.rs` → `round/` (`intent`·`wait`·`menu`·`plan`·`reflow_step`·`legacy`·`shadow`·`tray_sync`·`update_round`·`tests`)
- `crates/qt6-app/src/commands/watch/session.rs` → `session/` (`begin`·`lifecycle`·`policy`)
- `crates/qt6-app/src/update/staging.rs` → `update/staging/` (`lock`·`sweep`·`helper`·`launch`)
- `crates/qt6-updater/src/lib.rs` → `error`·`options`·`hash`·`process`·`backup`·`env`·`install`·`readiness`
- `crates/qt6-win32/src/real.rs` → `real/` (`handles`·`text`·`tree`·`backend`)

검증: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace`(220 passed, 0 failed) 통과. CodeGraph 인덱스 동기화 완료.

## 1. Executive Summary

프로파일 검증, 복원 저널, 단일 인스턴스, 재시도 예산, 서명된 업데이트 등 기본 안전 장치는 잘 갖춰져 있다. 기존 감사 후속으로 들어간 차단 의도 영속화, 마샬 단일 비행, Loader 교체 상태 분리, 트레이 업데이트 설치도 현재 구현과 테스트에 존재한다. 이전 문서의 조치 전 이슈를 그대로 재등록하지 않았다.

전체 평가는 **Needs Work**, 위험도는 **중간, 단 원격 주입 타임아웃에 높은 영향도의 잔여 위험**이다. 일반 실행이 항상 실패한다는 의미는 아니다. 대부분 문제는 비정상 지연, 로그인 직후 셸 지연, 명시적 레거시 모드 등 특정 조건에 한정된다.

가장 중요한 문제는 다음 네 가지다.

1. **ISSUE-001 / High / Likely:** 원격 `LoadLibraryW` 대기가 시간 초과해도 스레드 인자 메모리를 해제한다. 카카오톡 내부 스레드가 해제된 경로 버퍼를 사용할 위험이 있다.
2. **ISSUE-002 / Medium / Confirmed:** 메뉴 적용 검증 실패로 `suspended=true`가 되어도 이미 계산한 `do_apply`가 참으로 남아, 레거시 경로가 해당 라운드에 적용될 수 있다.
3. **ISSUE-003 / Medium / Confirmed:** 같은 프로세스 안에서 HWND가 재사용되면 정상 창을 과거 광고 창으로 오인해 복원한다. FakeWin32로 실제 `show_calls=1`을 재현했다.
4. **ISSUE-004 / Medium / Confirmed:** 초기 트레이 설치 실패 후 카카오톡을 기다리는 동안에는 트레이 재설치가 실행되지 않는다. 셸이 준비되어도 카카오톡 실행 전까지 아이콘이 나타나지 않는다.

**데이터 손상/유실:** 채팅 DB, 카카오톡 설치 파일, hosts/DNS를 쓰는 경로는 확인하지 못했다. 앱 자체 JSON과 업데이트 파일은 저장·교체 대상이다. 사용자 데이터 손상이나 유실을 재현하지 않았고, 이를 확정된 문제로 보고하지 않는다. 다만 ISSUE-001은 대상 프로세스의 메모리 수명 문제이므로 카카오톡 오동작·충돌 가능성을 배제할 수 없다. 앱 자체 설정의 전원 손실 내구성과 저장 실패 전달도 보완 여지가 있다.

가장 먼저 원격 스레드 수명과 버퍼 소유권을 수정하고, 검증 실패가 같은 라운드에 즉시 적용되도록 한 다음, 레거시 복원의 창 동일성 검사를 강화해야 한다.

## 2. Project Understanding

### 목적과 개발 규칙

Windows 10/11 x64의 카카오톡 PC 베타 `KakaoTalkUI.exe`를 대상으로 하단 광고와 빈 공간을 없애는 Rust + native C 앱이다. 인자 없는 실행은 감시·적용 모드로 정규화되고, GUI 실행은 트레이에서 제어한다. 트레이의 지속 차단 의도는 `qt6_settings.json`에 저장된다.

저장소 내 `CLAUDE.md`와 `AGENTS.md`는 발견되지 않았다. 이번 대화에서 제공된 AGENTS 지침(CodeGraph 우선, 별도 브랜치/워크트리 생성 금지, claude-mem 자동 사용 금지)을 적용했다. 저장소의 추가 규칙은 `QT6_QUALITY_GATES.md`, 아키텍처 문서와 릴리스 문서에서 확인했다. 감사 당시 이미 별도 이름의 브랜치가 체크아웃되어 있어 현재 대상을 유지했다.

### Entrypoint와 모듈

| 위치 | 역할 |
| --- | --- |
| `crates/qt6-app/src/main.rs:25` | 준비 handshake, CLI 파싱·기본 모드 정규화, 진단/시작프로그램/업데이트/감시/단발 적용 분기 |
| `commands/watch/mod.rs:14`, `session.rs` | 상주 초기화, 트레이·후크·드리프트·타깃 재탐색·종료 복원 |
| `commands/watch/round.rs` | 메뉴 명령, 적용 계획, 리플로우 및 레거시 분기, 상태 표시 |
| `crates/qt6-core` | WindowNode, 프로파일, 구조·기하·광고 증거를 결합하는 순수 판정 |
| `crates/qt6-engine` | 검증, 안전 게이트, 레거시 적용, 복원 저널·리스폰 회로 |
| `crates/qt6-win32` | 프로세스/창 관찰, WinEventHook, HWND 조작, 서명, 뮤텍스, 트레이, HKCU 시작프로그램 |
| `crates/qt6-app/src/reflow.rs` | 내장 헬퍼 해시 검증·추출, 프로토콜 확인, 세션 상태 파일, 시작/복원 대기 |
| `native/reflow/injector.c:663` | EXE·Qt DLL 핀 검증, 대상별 잠금, DLL 주입, inspect/apply/hold/restore |
| `native/reflow/payload.c:319`, `qtlive.c` | 원격 작업 진입, GUI 스레드 마샬링, QML 트리 검증, Loader visibility 변경 |
| `crates/qt6-app/src/update`, `crates/qt6-updater` | HTTPS 다운로드·매니페스트 서명 검증·스테이징·교체·롤백·재실행 |

### 저장 방식·외부 의존성

- `%APPDATA%/KakaoTalkQt6AdBlocker/`: 설정, 레거시 복원 저널, 회전 로그, `watch-stop.request`.
- 그 아래 `reflow-runtime/`: 해시 이름의 헬퍼 EXE/DLL, 세션별 식별자가 포함된 상태 JSON, 복원 요청 파일, 진단 산출물.
- HKCU Run/StartupApproved: 로그인 자동 시작 및 실효 상태. 시스템 네트워크 설정과 별개다.
- `%TEMP%`: 업데이트 다운로드·헬퍼 스테이징·프로세스 간 업데이트 락. 설치 폴더에는 교체 준비 파일·`.old` 백업·해시 사이드카를 사용한다.
- DB, SQL, DB migration, 서버 측 사용자 저장소는 없다. 관련 트랜잭션 감사는 파일 교체·설정·저널에 집중했다.
- 주요 의존성: `windows` 0.62, `ureq` 3.4, `serde_json`, `clap`, `crossbeam-channel`, `sha2`, `ed25519-dalek` 3.0. 버전은 Cargo.toml 기준이며 의존성 취약점 DB와 대조하지 않았다.
- 기본 리플로우는 MSVC와 특정 Qt DLL ABI/해시에 의존한다. Python/Frida 실험 스크립트는 기본 배포 실행 흐름과 구분했다.

### 핵심 실행 흐름

```text
더블클릭 / --tray / --watch
 → CLI 정규화 → WatchSession::begin
 → 단일 인스턴스·설정 잠금 → 설정/시작프로그램 확인 → 트레이 설치
 → 타깃 탐색/대기 → EXE 해시·서명 검증 → 후크 설치·저널 로드
 → run_watch: 메뉴·타깃 재시작·드리프트 확인 → plan_round
 → run_reflow_step → ReflowRuntime::ensure_running
 → 헬퍼 해시/프로토콜 → injector::wmain
 → EXE/Qt DLL 핀 + 대상별 mutex → inject_payload
 → ReflowOp → qt_run_on_gui → 트리/기하 검증 → Loader 숨김
 → 기하 사후검증 → APPLIED_EXPERIMENT → 주기 유지
 → OFF/종료/부모 종료 → OP_RESTORE → 최종 상태 → 헬퍼 정리
```

```text
--apply 또는 --watch --no-reflow
 → 타깃 검증 → 스냅샷 → 복합 광고 판정 → MutationSafetyGate
 → IsWindow/PID 확인 → SW_HIDE → 메모리 저널 → JSON 저장
 → --off / --restore-and-exit / 종료
 → PID·시작 시각 확인 → SW_SHOWNA → 복원 결과·저널 저장
```

```text
트레이 업데이트 확인 → 별도 스레드 → HTTPS + 제한된 재시도
 → 매니페스트 Ed25519/태그/URL/해시/크기/만료/버전 검증 → 메뉴 활성화
업데이트 설치 / --update
 → 새 버전 확인 → 상주 복원·종료 → 스테이징/헬퍼 호환성 확인
 → 다운로드 크기·해시 확인 → updater 실행 → 기존 프로세스 종료 대기
 → 교체 직전 재해시 → 로컬 동기화 복사 → 백업/설치 rename
 → 새 EXE handshake·생존 확인 → 성공 시 백업 정리 / 실패 시 롤백
```

공유 상태는 WatchSession의 적용 의도·중단 상태·재시도 이력, Engine의 저널·판정 캐시, 후크/트레이의 전역 채널 슬롯, 업데이트 atomic 플래그 및 파일 락이다. 파일 저장이 원자적이라는 사실과 여러 read-modify-write 작업 전체가 직렬화된다는 사실은 구분했다.

## 3. Audit Coverage & Limitations

### 실제 확인 범위

| 영역 | 확인 내용 |
| --- | --- |
| 문서·빌드 | README, 기존 PROJECT_AUDIT, 품질 게이트, 아키텍처/인계 문서, 릴리스 문서, workspace/crate Cargo.toml, toolchain, app build.rs, 네이티브 빌드 스크립트, CI |
| 사용자 실행 | main, 기본 모드 정책, 단발 apply/restore, watch 초기화·루프·라운드·종료, target 검증·캐시 |
| 변경·복원 | Engine::apply, gate 관련 테스트, RestoreJournal 저장·세대 정리·복원, Real/FakeWin32, 네이티브 로더·원격 op·payload·GUI 마샬링 |
| 상주·설정 | 타깃 대기/재시작, 드리프트, 트레이 초기 등록/재시도/메시지 펌프, 설정 JSON·시작프로그램 의도 저장, 후크·로그 |
| 업데이트 | HTTP timeout/retry/상한/해시, 서명된 매니페스트, 스테이징·락·헬퍼 프로토콜, 교체·백업·롤백 경로와 테스트 |

CodeGraph MCP를 실제 사용했다. `main → commands`, `run_watch → session/round/teardown`, `Engine::apply → journal/Win32Backend`, `restore → restore_all → show_window_noactivate`, `wmain → inject_payload/run_remote_op/unload_payload`, `update_executable_with → restore_previous_version → replace_file` 등의 관계와 영향 모듈을 탐색했다. 인터페이스→실제/Fake 구현 관계도 확인했다.

일부 결과는 인덱스 이후 파일 변경을 경고하거나 본문을 생략했다. 해당 파일(`session.rs`, `round.rs`, `reflow.rs`, `injector.c`, `qtlive.c`, `settings.rs`, `startup.rs`, `modes.rs`, 업데이트 staging/command, tray 등)은 현재 디스크 소스로 보완했다. 그래프의 오래된 줄 번호를 그대로 인용하지 않았으며 이슈 위치는 현재 소스 기준이다. CodeGraph는 정적 호출 탐색이므로 원격 스레드·OS 메시지·런타임 GUI 상태를 검증하는 수단은 아니다. 그래프가 “테스트 없음”으로 표시한 경우에도 실제 테스트 파일을 별도로 확인했다.

### 실행한 검증

| 명령/검증 | 결과 및 범위 |
| --- | --- |
| `cargo test --workspace --offline --locked` | 종료 코드 0. workspace 단위·통합·문서 테스트 통과. 신규 의존성 설치 없음 |
| `cargo test -p qt6-app --example sign_update --offline --locked` | 종료 코드 0, 4 passed |
| 현행 소스 MSVC 빌드: marshal/walk/session_lock/sha selftest | `target/audit-native/`에 별도 빌드. `/O2 /W3 /WX`, 모두 컴파일 성공 |
| `target/audit-native/marshal_selftest.exe` | 종료 코드 0, `marshal_selftest: ok` |
| `target/audit-native/walk_selftest.exe` | 종료 코드 0, `walk_selftest: ok` |
| `target/audit-native/session_lock_selftest.exe` | 종료 코드 0, `session_lock_selftest: ok` |
| `sha_selftest.exe native/reflow/reflow_proto.h` | 종료 코드 0. `Get-FileHash`와 SHA-256 일치: `c1768a1e0b64c4096bc82222556e619d63520ebac365a56566020a575ef24fae` |
| HWND 재사용 일회성 재현 | workspace에서 빌드된 rlib를 링크한 Rust 입력을 stdin으로 컴파일. 소스 저장 없이 FakeWin32만 사용. 출력 `status=Restored show_calls=1 normal_window_visible=true`, 종료 코드 0 |

테스트 도구는 Rust/Cargo 1.99.1, Windows MSVC x64 환경이다. Cargo는 incremental cache hard-link 실패 후 copy 사용 경고를 출력했지만 테스트는 통과했다. 네이티브 빌드 배치에서는 vcvars의 `vswhere.exe` 탐색 경고와 bare 실행 파일명 호출 실패가 있었고, 이후 생성된 실행 파일을 **명시적 경로로 직접 실행하여** 위 결과를 확인했다. 해당 초기 배치 전체를 성공한 테스트 실행으로 세지 않았다.

### 미검증·제약

- 실제 카카오톡에 주입/은닉/복원하는 실기 E2E는 실행하지 않았다. 실제 사용자 데이터, 시작프로그램 레지스트리, 배포 설치본을 변경하지 않았다.
- ISSUE-001의 loader-lock 지연/충돌은 실제 대상에서 재현하지 않았다. ISSUE-002/004는 코드 흐름 확인이며 셸·서명 실패를 주입한 실기 재현은 아니다.
- 네이티브 전체 배포 헬퍼·payload를 새로 묶은 release 빌드는 수행하지 않았다. 공식 네이티브 빌드 스크립트는 추적 중인 `profile_pins.h`를 재생성하므로 그대로 실행하지 않았다. Rust 테스트가 사용하는 기존 내장 헬퍼와 새 셀프테스트는 검증 범위가 다르다.
- 실제 GitHub 다운로드·업데이트 설치·롤백, 네트워크 장애, OS 로그오프/종료, DPI/다중 모니터, AV 간섭, 장시간 부하 검증은 하지 않았다.
- Linux/macOS/ARM64는 실행하지 않았다. 제품의 명시적 지원 범위는 Windows x64다. 미지원 OS를 기능 버그로 분류하지 않았다.
- clippy, cargo audit, mutation testing, fuzzing, live smoke 스크립트는 실행하지 않았다. 외부 취약점 조사도 범위 밖이다.
- “통과”는 위 명령의 범위에 한정되며 실제 광고 제거·채팅 기능 무영향을 보증하지 않는다.

## 4. High-Risk Issues

이 절에는 반증되지 않은 Confirmed/Likely만 기록한다. 절 제목과 별개로 개별 심각도는 아래와 같으며, Medium을 High로 올려 세지 않았다.

### [ISSUE-001] 원격 DLL 로드 시간 초과 시 사용 중일 수 있는 인자 메모리 해제

- **위치:** `native/reflow/injector.c:404` `inject_payload`, 특히 426~439행.
- **우선순위:** High
- **신뢰도:** Likely
- **문제:** `CreateRemoteThread(... LoadLibraryW, remote_path ...)` 후 30초 대기를 하지만, 대기 결과와 무관하게 스레드 핸들을 닫고 `VirtualFreeEx(remote_path)`를 수행한다. `WAIT_TIMEOUT`은 원격 스레드 종료 확인이 아니다.
- **발생 조건:** DLL 로드가 loader lock, 지연된 스레드 시작, 디스크/보안 프로그램 간섭 등으로 30초를 초과하고 아직 경로 인자를 읽거나 사용할 수 있는 상태일 때. 정상적인 빠른 로드에는 해당하지 않는다.
- **영향:** 카카오톡 내부의 LoadLibrary 스레드가 해제된 주소를 참조할 수 있다. 로드 실패, 메모리 접근 예외, 대상 앱 충돌 가능성이 있으며 실제 충돌/사용자 데이터 손상은 미재현이다.
- **근거:** 426~427행에서 원격 경로를 스레드 인자로 넘김 → 433행 유한 대기 → 435~436행 무조건 핸들 닫기·버퍼 해제 → 437행에서야 실패 판정. 위험한 정리 순서가 production 주입 경로에 존재한다.
- **반증 확인:** EXE/DLL 해시 핀과 대상별 mutex는 대상 신뢰성과 세션 충돌을 막지만 스레드 종료를 보장하지 않는다. `run_remote_op`는 동일 파일 531~535행에서 시간 초과 시 버퍼를 남기고 `unload_unsafe`로 보호하지만, `inject_payload`에는 그 보호가 적용되지 않는다. 실패 반환이나 helper 종료도 이미 생성한 대상 프로세스 스레드의 종료 증거가 아니다.
- **호출/영향 범위:** CodeGraph에서 `wmain → inject_payload` 호출 확인. 기본 `run_reflow_step → ensure_running → helper` 및 helper의 inspect 경로에 도달하며, `ReflowOp` 실행 이전 로드 단계의 문제다. 실험 Python 경로만의 문제가 아니다.
- **권장 수정 방향:** 종료가 확인된 경우에만 인자 버퍼를 해제한다. 시간 초과 시 스레드/버퍼 소유권을 보존해 종료 후 회수하거나, 대상 프로세스 수명까지 남기는 보수적 정책을 명시한다. 원격 스레드를 강제 종료하는 방식으로 우회하지 않는다.
- **필요한 회귀 테스트:** 자체 Windows fixture에서 원격 시작 또는 로더 진입을 30초 이상 지연한다. helper가 실패를 반환해도 fixture가 인자를 읽을 때 버퍼가 유효하고, 완료 후에만 회수됨을 확인한다. 정상 완료·CreateRemoteThread 실패도 함께 검사한다.

### [ISSUE-002] 메뉴 적용 검증 실패가 현재 라운드의 적용 계획에 반영되지 않음

- **위치:** `crates/qt6-app/src/commands/watch/round.rs:179` `plan_round`, `run_legacy_apply_step:290`; `commands/watch/mod.rs:68` 이후 분기.
- **우선순위:** Medium
- **신뢰도:** Confirmed (코드 흐름)
- **문제:** 함수 시작 시 `do_apply = session.apply_mode && !session.suspended`를 계산한다. 이후 메뉴 적용의 빌드 검증이 실패하면 `session.suspended=true`를 설정하지만 지역 `do_apply`를 false로 바꾸지 않는다. 반환된 계획은 여전히 적용 허용이다.
- **발생 조건:** 이미 차단 ON·중단 아님인 세션에서 [지금 광고 적용]을 누르고, 해당 시점의 전체 검증이 실패할 때. 특히 `--watch --no-reflow`에서 정기 드리프트 검사가 아직 도래하지 않았거나 quick 검사와 전체 서명 검사의 결과가 다를 때.
- **영향:** “빌드 검증 실패: 적용 보류” 표시와 달리 해당 라운드에서 legacy `Engine::apply(..., true)`가 호출된다. 광고 판정 조건을 만족하는 창이 있으면 검증 실패 상태에서도 추가 은닉할 수 있다. 다음 라운드는 중단된다.
- **근거:** round.rs 180행에서 미리 계산 → 188~194행에서 검증 실패와 세션 중단만 설정 → 205~208행에서 기존 값 반환 → mod.rs의 `plan.do_apply` 분기 → round.rs 310~312행에서 `build_verified=true` 상수 전달.
- **반증 확인:** caller는 `check_drift`를 먼저 호출하지만 이 검사는 30초 간격으로 생략될 수 있다. 함수 내 실패 분기 뒤의 재검사도 없다. Engine 게이트는 전달받은 bool을 사용하며 서명을 독립 재검증하지 않는다. 기본 네이티브 리플로우에는 helper의 EXE/DLL 재검증이 있으므로 동일한 미검증 은닉 영향을 기본 경로 전체로 확대하지 않았다. 레거시 경로는 실제 CLI 분기로 살아 있다.
- **호출/영향 범위:** CodeGraph의 `run_watch → plan_round → run_legacy_apply_step → Engine::apply → Win32Backend::hide_window`. 상태 표시와 실행 계획 간 불일치이며 단발 `--apply`의 초기 검증 분기는 별도다.
- **권장 수정 방향:** 검증 실패/중단이면 즉시 적용 불가 계획을 반환하거나 모든 상태 전이 후 최종 적용 여부를 계산한다. 레거시 실행 직전에도 현 세션 검증 상태를 명시적으로 전달한다.
- **필요한 회귀 테스트:** `apply_mode=true`, `suspended=false`, 메뉴 적용=true, 검증기=false를 주입한다. `suspended=true`, `do_apply=false`, hide 호출 0을 기대한다. 정기 검사 미도래와 전체 서명 검증만 실패하는 경우도 포함한다.

### [ISSUE-003] 같은 프로세스의 재사용 HWND를 과거 광고 창으로 복원

- **위치:** `crates/qt6-engine/src/journal.rs:301` `RestoreJournal::restore_all`; `qt6-win32/src/real.rs:249` `show_window_noactivate`.
- **우선순위:** Medium
- **신뢰도:** Confirmed (모의 재현 + 코드 흐름)
- **문제:** 저널은 `class_name`을 저장하지만 복원은 PID·프로세스 시작 시각·IsWindow·현재 PID만 확인한다. 동일 프로세스가 광고 HWND를 파괴하고 같은 숫자를 정상 창에 재사용하면 이 검사를 모두 통과한다.
- **발생 조건:** 레거시 적용 후 원래 HWND가 파괴되고, 같은 카카오톡 프로세스에서 동일한 숫자의 HWND가 새 정상 창에 할당된 뒤 복원을 수행할 때. 프로세스 재시작이나 다른 PID로 재사용되는 경우와 구분된다.
- **영향:** 원래 변경하지 않은 설정/정상 창 등에 `SW_SHOWNA`를 호출하고 저널을 복원 완료로 닫는다. 원치 않는 창 노출 및 앱 UI 상태 변경. 기본 QML Loader 경로에는 이 저널 기반 복원이 직접 사용되지 않는다.
- **근거:** journal.rs 309~316행은 프로세스 세대만 확인하고, 337~348행은 현재 PID 확인 후 곧바로 show한다. 일회성 FakeWin32 재현에서 저널 클래스 `Qt6103QWindowIcon`과 실제 클래스 `NormalSettingsDialog`를 다르게 했는데도 `status=Restored show_calls=1 normal_window_visible=true`였다.
- **반증 확인:** `was_visible=false` 보호는 과거 광고가 visible=true였던 정상 기록에는 적용되지 않는다. `retire_stale_generations`와 `prune_dead_entries`도 같은 살아 있는 프로세스의 새 창을 구분하지 못한다. RealWin32 wrapper에도 클래스/owner/창 세대 검사가 없다. 기존 `restore_refuses_reused_handle` 테스트는 시작 시각을 변경하는 경우만 확인한다.
- **호출/영향 범위:** CodeGraph의 `Engine::restore → RestoreJournal::restore_all → Win32Backend::show_window_noactivate → RealWin32/FakeWin32`. production caller는 `run_restore`, 트레이 복원, watch teardown이다. 단발 `--apply`와 `--watch --no-reflow`의 기록이 영향을 받는다.
- **권장 수정 방향:** 복원 직전 저장된 클래스·owner·구조 증거를 다시 검증하고, 창 파괴/생성 세대 또는 명확한 소유권 증거를 관리한다. 같은 클래스까지 재사용될 수 있으므로 클래스 비교만으로 완전 해결됐다고 간주하지 않는다. 확신할 수 없으면 복원하지 않고 NotOwned로 보고한다.
- **필요한 회귀 테스트:** 동일 PID·동일 process_start·동일 숫자의 HWND에 다른 클래스/owner의 정상 창을 넣어 show 호출 0을 기대한다. 같은 Qt 클래스의 정상 창으로 재사용되는 경우도 검사한다. 원래 광고 창이 그대로 살아 있으면 정상 복원되어야 한다.

### [ISSUE-004] 카카오톡 실행 대기 중 초기 트레이 설치 실패가 회복되지 않음

- **위치:** `crates/qt6-app/src/commands/watch/session.rs` `WatchSession::begin`, `retry_tray_install_if_due`, `wait_for_target:505`; `commands/watch/mod.rs:38`.
- **우선순위:** Medium
- **신뢰도:** Confirmed (코드 흐름)
- **문제:** 초기 설치 실패 시 다음 재시도를 예약하지만, 타깃이 없으면 `begin`이 곧바로 blocking `wait_for_target(None, ...)`에 들어간다. 대기 루프는 기존 tray 핸들을 펌프할 뿐 새 핸들을 설치하지 않는다. 재시도 함수는 `begin`이 반환한 뒤의 main watch 루프에만 있다.
- **발생 조건:** 로그인 자동 시작 때 탐색기 준비가 초기 설치 대기/재시도보다 늦고 카카오톡도 아직 실행되지 않은 경우. 이후 탐색기가 정상화되어도 타깃 대기가 계속되는 동안 발생한다.
- **영향:** 프로세스는 살아 있지만 아이콘이 없어 상태 확인·메뉴 종료·설정 조작이 불가능하다. 카카오톡을 실행하면 대기를 벗어나 나중에 트레이 설치를 재시도한다. CLI `--stop`은 여전히 우회 수단이다.
- **근거:** begin의 `next_tray_retry` 설정 이후 타깃 대기 호출; wait_for_target 530~547행에는 `if let Some((t, rx)) = tray` 처리와 sleep만 있다. `retry_tray_install_if_due`를 실행하는 mod.rs 38행은 세션 생성 완료 후에만 도달한다.
- **반증 확인:** TrayHandle::install의 셸 대기와 NIM_ADD 재시도는 유한하며 최종 Err가 가능하다. TaskbarCreated 재등록은 기존 핸들/창이 있을 때의 보호로, 설치 실패 후 `tray=None`인 대기를 해결하지 못한다. 대기 루프의 --stop 파일 처리는 살아 있어 프로세스 전체 hang으로 과장하지 않았다.
- **호출/영향 범위:** CodeGraph의 `main → run_watch → WatchSession::begin → wait_for_target`, 별도 `run_watch → retry_tray_install_if_due`. 기본 더블클릭/로그인 트레이 모드 초기 대기 흐름에 영향.
- **권장 수정 방향:** 타깃 대기도 통합 세션 이벤트 루프의 상태로 처리하거나, 대기 함수가 트레이 재설치 콜백과 가변 핸들을 관리하도록 한다. 카카오톡 부재와 셸 회복을 독립적으로 처리한다.
- **필요한 회귀 테스트:** 초기 tray install=Err, 타깃 없음, 30초 후 셸 준비=true를 주입한다. 타깃을 계속 None으로 둬도 아이콘이 생성되고 종료 명령을 받을 수 있어야 한다. 대기 중 --stop도 계속 유효해야 한다.

## 5. Potential Functional Gaps

아래는 확정 이슈와 구분한 기능·안정성 보완 후보다.

| 분류 | 항목과 근거 | 판단 |
| --- | --- | --- |
| Confirmed Gap | 카카오톡 부재 대기 중 메뉴 처리: `wait_for_target`는 상태 보기/종료 외 명령을 “카카오톡이 실행되면 사용할 수 있습니다”로 소비한다 | 업데이트 확인·설치, 시작프로그램 토글, 로그 열기는 타깃 없이도 가능한 기능이다. 현재는 의도적으로 제한된 UX이며 정상 실행 중 버그로 분류하지 않음 |
| Confirmed Gap | 차단 의도 저장 실패를 `persist_blocking_intent_to`가 로그에만 남기고 호출자에 반환하지 않음 | 디스크 부족/권한 실패 때 현재 세션의 OFF와 다음 실행의 저장값이 다를 수 있다. 사용자에게 영속 저장 실패를 표시할 필요가 있음 |
| Confirmed Gap | 설정 저장은 write+rename이지만 `sync_all`이 없음. 저널은 sync_all 후 rename | 전원 손실 내구성은 원자적 rename과 다른 보장이다. 실제 손상/유실은 미재현이며 채팅 DB 손상으로 확대하지 않음 |
| Confirmed Gap | 업데이트 readiness가 `main` 맨 앞에서 응답하고 3초 체류함 | CLI·프로파일·트레이·감시 초기화 완료를 검증하는 health check는 아니다. 기존의 프로세스 기동 확인 계약과 별개로 후속 정상화 검증을 고려할 수 있음 |
| Likely Gap | 네이티브 apply 도중 변경 후 오류, adopted layout 소유권, restore 후 실제 기하/가시 상태를 검증하는 장애 주입 테스트 | injector의 apply 실패 반환과 restore tail에는 여러 예외 경로가 있다. 실제 오복원까지 입증하지 않은 후보를 별도 확정 이슈로 늘리지 않고 fixture 검증 대상으로 남김 |
| Confirmed Gap | CI에 실제 카카오톡 Qt/QML 실행 흐름, OS 종료, 장시간 동작을 증명하는 lane 없음 | 현행 자동 테스트는 pure/fake/native selftest 중심. 품질 문서의 실기/fixture/mutation 전체 카탈로그가 구현됐다는 뜻은 아님 |

다중 카카오톡 인스턴스 전체 동시 차단, 미지원 OS 지원, 원격 프로파일 자동 업데이트는 현재 명시된 제품 목적만으로 필수 기능이라 확정하지 않았다.

## 6. Documentation Mismatches

1. **품질 게이트와 현행 기본 경로의 정책 불일치:** `QT6_QUALITY_GATES.md`의 I01은 “no --apply => zero mutation”이지만 `normalize_default_mode`는 인자 없는 실행·일반 watch/tray를 내부 apply로 전환한다. 문서에는 메인/QML 렌더 영역 변경을 허용하지 않는 과거 지원 승격 기준도 남아 있지만 기본 구현은 payload를 주입해 QML Loader를 변경한다. 과거 독립 HWND 정책과 현재 내부 리플로우 정책을 구분해 적용 가능한 불변조건을 다시 정의해야 한다. 정책 불일치를 곧바로 모든 기본 적용이 잘못됐다는 버그로 분류하지 않았다.
2. **README의 무조건적인 복원 표현:** “언제든 100% 원상 복구”, “프로그램 종료 시 … 즉시 복원”은 실제 `RESTORE_FAILED`, 15초 helper 복원 대기/kill, 비정상 종료 후 카카오톡 재시작 안내와 일치하지 않는다. 정상 종료에서의 복원 시도와 실패 시 복구 방법으로 설명을 좁힐 필요가 있다.
3. **Rust 버전 고정 표현:** README/RELEASE는 toolchain이 고정됐다고 설명하지만 `rust-toolchain.toml`의 `channel = "stable"`은 이동 채널이다. Cargo.lock은 crate 버전을 고정하지만 compiler 버전까지 고정하지 않는다. 재현 가능한 빌드를 말하려면 구체 버전 또는 실제 사용 버전 기록이 필요하다.
4. **설정 설명의 내구성:** 기존 감사 문서의 설정·저널 모두 sync_all 후 rename이라는 설명은 현행 설정 저장과 다르다. 이번 문서에서는 저널과 설정을 구분했다.

CLAUDE.md/저장소 AGENTS.md는 없으므로 이들 파일과의 구현 비교는 할 수 없었다. README의 트레이 업데이트 설치 메뉴와 차단 의도 영속화 설명은 현재 코드에서 확인되어 더 이상 누락으로 기록하지 않는다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

1. ISSUE-001: 원격 로드 완료 전 경로 버퍼 해제를 금지한다. 타임아웃·WAIT_FAILED·완료의 소유권 전이를 명시하고 자체 fixture로 검증한다.
2. ISSUE-002: 최종 검증 결과로 적용 계획을 생성한다. 실패 라운드에서 legacy hide가 0인지 확인한다.
3. ISSUE-003: 복원 대상의 창 동일성·소유권을 강화한다. 같은 PID/시작 시각의 다른 창은 복원하지 않는다.

현재 채팅 데이터 파괴나 자격증명 탈취가 확인된 것은 아니므로, 그에 대한 긴급 복구·키 교체를 제안하지 않는다.

### Phase 2 — Stability

1. ISSUE-004: 타깃 대기 중에도 트레이 설치/메뉴/종료를 진행한다.
2. 영속 의도와 저널 저장 실패를 사용자 상태 및 종료 코드에 일관되게 전달하고, 저장 실패 후 재시작 동작을 정의한다.
3. 네이티브 apply/restore의 부분 성공, 비정상 종료, 초기화 중 --stop, AV/loader lock 지연을 장애 주입 fixture로 검증한다.
4. 업데이트는 다운로드·기동 확인과 감시 기능 준비를 구분하고, 실패 시 이전 버전 재실행까지 통합 검증한다.

### Phase 3 — Structural

1. 검증기·시계·tray 설치·원격 메모리/스레드 API를 주입 가능하게 해 실패 전이를 직접 테스트한다.
2. 타깃 대기/활성/중단/종료를 동일 이벤트 루프에서 처리한다. 메뉴 명령을 bool로 합치는 현재 정책도 순서·중복 입력 요구에 맞춰 검증한다.
3. 기본 리플로우와 legacy의 안전 규칙·지원 범위·테스트 증거를 분리하고 품질 게이트를 실제 동작에 맞춘다.
4. CI에서 네이티브 소스→번들→Rust 실행 파일의 정합과 Windows fixture 복원 왕복을 검증한다.

이 계획은 제안이며 이번 감사에서 실제 수정하지 않았다.

## 8. Test Recommendations

아래는 **향후 필요한 테스트**다. 3절의 실행 완료 목록과 구분한다.

| 종류 | 입력 조건/대상 | 기대 결과 |
| --- | --- | --- |
| Unit / Regression | ISSUE-002: 기존 ON 세션, 메뉴 적용=true, 검증=false, 정기 드리프트 검사 미도래 | do_apply=false, suspended=true, hide=0, 검증 보류 표시 |
| Unit / Regression | ISSUE-003: 동일 PID/start/HWND, 클래스·owner를 정상 창으로 교체 | NotOwned, show=0. 기존 광고 객체가 유지된 경우만 Restored |
| Unit / Concurrency | 메뉴 적용·끄기·복원 명령을 같은 펌프 주기/연속 주기에 전달 | 정책상 최종 의도와 실제 helper·설정값이 일치. 명령 유실·중복 helper 없음 |
| Unit / Integration | ISSUE-004: 타깃 없음, tray 설치 실패→30초 후 성공, 시계 주입 | 카카오톡 실행 없이 아이콘 설치, 메뉴 종료 정상. polling 간격·CPU 대기 유지 |
| Integration / Platform-specific | ISSUE-001: 자체 fixture의 로더/원격 시작을 30초 이상 지연 | 원격 인자 버퍼가 실행 완료까지 유효. 대상 충돌/강제 스레드 종료 없음 |
| Integration | 원격 작업 timeout·부분 readback·apply 후 진단 출력 실패·restore 실패 주입 | 성공 상태를 남기지 않음. 원격 작업 중 DLL unload 없음. 복원 실패 근거와 재실행 안내 보존 |
| Integration / File | 자체 임시 디렉터리에서 설정 쓰기/rename 실패, 저널 저장 실패, 손상 JSON | 이전 정상본 보존 또는 명시된 복구 동작, 사용자에게 저장 실패 표시. 실제 APPDATA 사용 금지 |
| Concurrency | 동일 대상에 두 helper, 서로 다른 control-dir, inspect와 apply 경합 | 대상별 mutex로 하나만 접근. 다른 세션 DLL을 unload하지 않음 |
| Concurrency | CLI 시작프로그램 등록과 트레이 의도 토글의 설정 read-modify-write 경합 | 독립 필드의 마지막 유효 변경이 보존됨. 원자적 파일 저장만으로 통과 처리하지 않음 |
| Integration / Network | 503→성공, 404, body 중단, connect/body timeout, 초과 크기·잘못된 hash | 일시 오류만 제한 재시도, 상한 준수, 설치본 변경 없음, 임시 파일/락 회수 |
| Integration / Update | 자체 fixture EXE의 handshake 미응답·조기 종료, rename 사이 helper 중단 | 백업 보존/복구, 이전 버전 재기동, 경로·hash 기록 일치. 실제 앱 설치본 사용 금지 |
| E2E | 명시적으로 승인된 실제 대상에서 기본 시작→광고 노출→ON/OFF→복원 종료 | 광고 제거 및 채팅 목록 확장, 정상 UI·focus 유지, 종료 후 원래 레이아웃. 미노출 세션은 NOT_OBSERVED |
| E2E | 카카오톡 없음→실행→종료→재실행, 미검증 빌드로 갱신 | 대기/재탐색 정상, 구세대 기록 정리, 미검증 빌드 mutation=0 |
| Platform-specific | Windows 10/11 x64, 한글·공백 경로, DPI 100/125/150%, 다중 모니터 | staging/실행/복원 경로 보존, 기하 검증의 정상 판정, 사용자 폴더 노출 없는 로그 |
| Platform-specific | Explorer 재시작·늦은 로그인 셸, Ctrl+C, WM_ENDSESSION, 초기화 중 --stop | 아이콘 회복, 중복 helper 없음, 제한 시간 내 복원 시도와 실패 보고 일치 |
| Long-running | 자체 fixture에서 장시간 재등장·객체 교체·event storm | bounded queue/스캔·백오프 유지, handle/원격 메모리/저널 증가 추적, 실패 예산의 의도된 초기화 |

## 9. Final Assessment

| 항목 | 평가 | 근거 |
| --- | --- | --- |
| Functional Correctness | Needs Work | 기본 기능과 후속 수정은 구현돼 있으나 현재 라운드 적용 계획과 복원 동일성에 반례가 있음 |
| Runtime Stability | Needs Work | bounded queue·타임아웃·재시도는 있으나 원격 로드 타임아웃의 메모리 수명 위험과 초기 대기 회복 누락이 있음 |
| Data Integrity | Acceptable | 채팅 DB/설치 파일 변경 경로 없음. 앱 저널·업데이트 보호 장치는 확인됨. 전원 손실·영속 저장 실패의 보장은 제한적 |
| Error Resilience | Needs Work | 다운로드 실패·롤백·드리프트 처리는 존재하지만 일부 실패가 실행 계획/사용자 상태에 일관되게 반영되지 않음 |
| Cross-platform Robustness | Acceptable | 명시된 Windows x64 범위 기준. 다른 OS는 지원 판정 대상이 아니며 DPI/Windows 버전별 실기는 미검증 |
| Test Confidence | Needs Work | workspace·서명 도구·native selftest 통과. 실제 QML E2E와 loader-timeout/같은 프로세스 HWND 재사용 회귀가 기존 테스트에 부족 |

**실제로 먼저 수정할 세 가지:**

1. **ISSUE-001:** 원격 LoadLibrary 스레드 완료 전 인자 메모리를 해제하지 않는다.
2. **ISSUE-002:** 검증 실패 라운드의 적용 계획을 즉시 취소한다.
3. **ISSUE-003:** 같은 프로세스의 재사용 HWND에 복원 명령을 보내지 않는다.
