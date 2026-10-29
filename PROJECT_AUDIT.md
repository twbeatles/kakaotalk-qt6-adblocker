# Project Audit — kakaotalk-qt6-adblocker

- 감사 일자: 2026-10-29 (UTC)
- 감사 범위: 기능 구현·런타임 안정성 + 직전 작업(에디션 2024 전환·릴리즈 이식성·문서 위생) 검증
- 감사 방식: 문서 정독 + 전 크레이트 소스 직접 열람 + ripgrep 기반 호출 추적 + 게이트 실행 + 신규 릴리스 도구 실측
- 주의: CodeGraph MCP는 이 세션에서 사용할 수 없어 사용하지 않았음. 아래 "호출/영향 범위"는 직접 파일 열람과 ripgrep 기반 기호 추적으로 작성했음. 실행하지 않은 테스트를 실행했다고 기술하지 않음.
- 주의: 감사 대상 트리는 미커밋 변경을 포함한다 (40+ 수정 파일, 신규 5건). HEAD 커밋 상태와 다르며, 본 리포트의 지적 중 일부는 미커밋 파일에 대한 것이다.

## 0. Follow-up — 직전 작업 검증 (2026-10-29)

이전 세션 작업 3건을 재검증했다. 검증은 `dev_check.ps1` 게이트와 동일(fmt → clippy `-D warnings` → `cargo test --workspace`)으로 수행했다.

- Rust 2024 전환: `Cargo.toml` edition `2024` + `rust-toolchain.toml` 신규. `gen` 예약어(`log.rs` → `generation`), let-chain 축소 8곳, `set_var`·`remove_var`의 `unsafe` 블록(Rust 2024 시맨틱)을 확인. `cargo update`는 이미 최신 호환이라 추가 변경 없음(getrandom 직접 의존 1건만 lock 추가).
- 타 PC 릴리스: `docs/RELEASE.md`, `scripts/new_release.ps1`, `crates/qt6-app/examples/sign_update.rs` 신규. 키 발급→공개키 확인→EXE 서명→`update.json` 생성 왕복을 실제 실행으로 확인. PS 파서 검사 0 오류.
- 문서 위생: `soulb`·`C:\Users\...`·`D:\twbeatles-repos\...`가 추적 파일에서 0건임을 `git grep`으로 확인. 세션값(PID·HWND·좌표)은 "단일 세션 예시" 표기로 일반화하고 기술 증거값은 유지.
## 1. Executive Summary

### 프로젝트 전체 상태

Windows 전용 Rust 네이티브 도구. 카카오톡 Qt6 베타(`KakaoTalkUI.exe`, 검증 빌드 26.9.2.447) 하단 광고 공간을 정리하고 채팅 목록을 확장한다. 5개 크레이트(`qt6-core` 순수 판정 / `qt6-win32` Win32 어댑터 / `qt6-engine` 상태 기계·저널·검증 / `qt6-app` CLI 진입점 / `qt6-updater` 셀프 업데이트 헬퍼)로 책임이 분리되어 있고, 관찰→판정→안전 게이트→적용→복원의 fail-closed 설계가 코드 전반에 일관되게 적용되어 있다.
`cargo test --workspace` 전 스위트 통과, 실행 중인 실제 카카오톡 프로세스(pid 23428) 대상 읽기 전용 E2E(`--self-check` 종료 0, `--shadow --json`에서 `confirmed_ads=1, mutations=0`)로 탐지 파이프라인이 실제 동작함을 확인했다.

### 전체 위험도

**Acceptable (배포 전 정리 필요).** 핵심 안전 설계(게이트·저널·복원·서명 업데이트)는 견고하고 게이트가 녹색이다. 남은 것은 릴리스 위생(.gitignore 공백·미커밋 도구)과 사소한 문구 오류 수준이다.

### 가장 중요한 문제 3개

1. [ISSUE-001] `.gitignore`가 릴리스 산출물·비밀키 패턴을 막지 못함 — Confirmed / Medium
2. [ISSUE-002] `reflow.rs:97` 오류 메시지의 스크립트명이 존재하지 않음 — Confirmed / Low
3. [ISSUE-003] `new_release.ps1` 다듬기(오자·BOM 의존·검증 순서) — Confirmed / Low
### 데이터 손상/유실 가능성

사용자 데이터(채팅·설정)를 직접 다루지 않으므로 사용자 데이터 유실 가능성은 사실상 없다. 업데이트 교체는 rename-rename(설치본→백업 이동 후 스테이징→설치본 이동) + 낡은 백업 덮어쓰기 + 중단 복구 + 해시 재검증으로 커버된다. 저널·설정 파일은 원자적 저장 + 손상 시 자가 치유(`.corrupt-<ts>.bak`)가 코드·테스트로 갖춰져 있다. 유일한 주의점은 릴리스 서명키가 리포지토리에 들어갈 경우이며, 현재 추적 파일에 키 물질은 없다(§3 확인).
### 가장 먼저 수정할 영역

`.gitignore`에 `dist/`·`*.zip`·`*.key`·`update.json.new`·`.qt6adb/` 추가, 미커밋 릴리스 도구 5건의 커밋 검토, `reflow.rs:97` 메시지 정정.
## 2. Project Understanding

### 프로젝트 목적

새 카카오톡 PC 베타(Qt6, `KakaoTalkUI.exe`, 검증 빌드 26.9.2.447) 하단 광고 공간을 제거하고 채팅 목록을 확장한다. 기본값은 레이아웃 확장 + 트레이 상주이며, `--no-reflow`(외부 Win32 숨김만), `--shadow`(변경 없는 관찰) 대체 경로가 있다. 관리자 권한 불필요(asInvoker), 설치된 카카오톡·hosts·DNS·네트워크는 변경하지 않는다.

### 주요 entrypoint

- `crates/qt6-app/src/main.rs` — 얇은 컴포지션 루트. 파싱(`cli/`) → 프로파일 로딩(`runtime/profile.rs`) → 분기(`commands/`).
  종료 코드 규약: 0 정상 / 2 지원 외 OS / 3 미검증 빌드 / 4 관찰 오류 / 5 복원 실패 / 6 권한·타깃 검증 실패.
- `crates/qt6-updater/src/main.rs` — 셀프 업데이트 헬퍼. `--protocol-version` / `--recover` / 교체 실행.
- `crates/qt6-app/examples/sign_update.rs` — 오프라인 릴리스 서명 헬퍼 (신규, 미커밋). `--generate-key` / `--public-key` / `--payload` / `--exe` 모드.
- `scripts/new_release.ps1` — 다른 PC 릴리스 진입점 (신규, 미커밋). 기본 드라이런, `-Publish` 시에만 태그·푸시·`gh release`.

### 핵심 모듈

| 모듈 | 책임 |
| :--- | :--- |
| `qt6-core` | 순수 판정. `evaluate`/`signals`/`profile`/`graph`/`model`. I/O 없음 |
| `qt6-win32` | Win32 어댑터. `RealWin32`(읽기+`SW_HIDE`/`SW_SHOWNA`만) / `FakeWin32` / `hook`(WinEventHook) / `tray` / `process` / `startup` / `signature` / `single_instance` |
| `qt6-engine` | `Engine`(관찰→게이트→적용→복원) / `gate`(MutationsSafetyGate) / `journal`(복원 저널, 영속+자가치유) / `verifier`(해시·서명·시작시각) |
| `qt6-app` | `cli`+`runtime`(console/instance/target/profile/redact/suspend)+`commands`(watch 세션/라운드 포함) / `update`(서명 매니페스트·다운로드·스테이징) / `settings`·`log`·`config`·`reflow` |
| `qt6-updater` | 원자적 교체 트랜잭션(`transaction`) + 준비 handshake + 롤백 |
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

- 카카오톡 베타 프로세스(관찰·검증 대상, 수정 대상 아님. Reflow 모드에서는 내부 Qt 속성 변경용 헬퍼가 대상 프로세스에 로드됨)
- GitHub Releases(업데이트 매니페스트·아티팩트, ed25519 서명 + URL 핀 + 해시·크기 검증)
- Windows OS API(Win32, WinVerifyTrust, 레지스트리 HKCU Run, 트레이)
- 빌드 시에만: MSVC(C++ 워크로드, 내장 실행기 제작용). Python/Frida는 `scripts/experimental/` 진단 도구 한정이며 본체 빌드에 불필요.

### 핵심 실행 흐름

`CLI 파싱 → 프로파일 로드 → 단일/설정 뮤텍스 → 타깃 탐색·검증(해시·서명·시작시각) → 후크+주기 재평가 → 게이트 판정 → 적용(SW_HIDE·저널 기록·영속 저장) → 종료/복원`

업데이트 흐름: `run_update → guard_single_instance → try_begin_update(프로세스 내) → check_for_update(서명 검증) → prepare_update(파일 락·헬퍼 해석·프로토콜 확인·스트리밍 다운로드+해시) → lock 인계(leak) → helper spawn → 프로세스 종료 → 헬퍼가 원자 교체`
## 3. Audit Coverage & Limitations

### 실제 확인한 주요 모듈

- 업데이트 채널 전 경로: `update/manifest.rs`(서명·URL pin·만료 검증), `update/http.rs`(재시도·상한·스트리밍 해시), `update/staging.rs`(락·헬퍼 해석·프로토콜 확인·스테이징·인계), `qt6-updater/transaction.rs`(원자 교체·백업·롤백), `update_cmd.rs`(단일 비행)
- 적용·복원: `engine/state.rs`(적용 TOCTOU 재확인·AlreadyHidden 건너뜀·저널 기록), `engine/journal.rs`(영속·자가치유), `commands/apply.rs`·`restore.rs`·`watch/round.rs`·`watch/session.rs`(뮤텍스·저널 저장 지점)
- 동시성: `single_instance.rs`(InstanceMutex·ConfigMutex), `hook.rs`(세대 가드), `tray/mod.rs`
- 신규: `examples/sign_update.rs` 전체, `new_release.ps1` 전체, `docs/RELEASE.md` 전체, `ci.yml` privacy 게이트
- 문서 링크: `README.md`·`docs/RELEASE.md`·`packaging/README.md`·`docs/PROVENANCE.md`의 상대 링크 전수 확인 (누락 NONE)

### CodeGraph로 분석한 호출 관계

CodeGraph MCP를 이 세션에서 사용할 수 없어 ripgrep 기반 기호 추적으로 대체했다.

- 뮤텍스 체인: `main.rs:90,106` + `watch/session.rs:61-70` + `apply.rs:24` → `InstanceMutex::acquire` + `ConfigMutex::acquire` (변경 경로 전체 커버 확인)
- 업데이트 체인: `run_update → try_begin_update → check_for_update → prepare_update → launch_helper → (프로세스 종료) → helper commit` (파일 락 `leak` 인계 확인)
- 저널 체인: `apply.rs:47,55,73` + `round.rs:106,212,225` + `watch/mod.rs:95` 저장, `session.rs:127`·`apply.rs:47` 로드 (라운드별 영속 확인)
- 서명 체인: `sign_update --exe → canonical_payload_python → ed25519 sign → update.json` / 검증 `parse_and_verify_manifest_with_key(UPDATE_PUBLIC_KEY_B64)` (테스트로 고정)

### 실행한 테스트

- `cargo fmt --all -- --check` → 종료 0
- `cargo clippy --workspace --all-targets -- -D warnings` → 종료 0
- `cargo test --workspace` → 종료 0 (전 스위트 통과, 실패 0)
- privacy 게이트 로직 로컬 재현: 추적 민감 산출물 0건, PII 패턴 0건. 패턴(`soulb|C:\Users\|D:\twbeatles-repos`)은 바이트 단위 확인 + 양성 대조(단일 백슬래시 경로 매칭 확인) + 음성 대조(일반 문구 불매칭 확인)로 실효성을 입증
- 읽기 전용 실측 E2E 2건 (실행 중 카카오톡 존재): `--self-check` 종료 0 (`target_processes: 1`, 프로파일 ok, `bundled_runtime: true`), `--shadow --json --rounds 1` 종료 0 (`confirmed_ads=1, mutations=0, target_pid=23428` — PID가 문서 예시와 달라 세션별 변동 표기의 정확성을 실증)
- 신규 서명 도구 실측: `--generate-key` → `--public-key` → `--exe` 서명 → `update.json` 생성 왕복 확인 (출력 스키마 `payload`+`signature` 정상)

### 확인하지 못한 환경/외부 서비스

- 카카오톡 미실행·재로그인·DPI 변경·장시간 상주·버전 드리프트 상황의 실측
- MSVC 네이티브 헬퍼 빌드(`build_native_reflow.ps1`) 재실행 (기존 산출물 `target/reflow-helper/` 재사용 확인만 함)
- 실제 GitHub Release 게시(`-Publish` 경로, `gh` 전송) — 드라이런까지만 확인
- 비-Windows 빌드·실행 (Windows 전용 설계)

## 4. High-Risk Issues

### [ISSUE-001] 릴리스 산출물·비밀키 패턴이 `.gitignore`에 없음

- **위치:** `.gitignore` (루트) / 영향: `scripts/new_release.ps1`, `docs/RELEASE.md` 절차 전체
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** `new_release.ps1`이 리포지토리 루트에 생성하는 `dist/`·`kakaotalk-qt6-adblocker-windows-x64.zip`·`update.json.new`와, 키 보관에 쓸 수 있는 `*.key`·`.qt6adb/` 경로에 대한 ignore 규칙이 없다. `git check-ignore -v`로 매칭 규칙 없음을 직접 확인했다.
- **발생 조건:** 릴리스 작업 후 `git add -A` 같은 일괄 스테이징을 하면 대용량 바이너리·ZIP이 딸려 들어가거나, 실수로 비밀키 파일이 커밋된다.
- **영향:** 대용량 산출물 오커밋(히스토리 오염). 비밀키 오커밋 시 업데이트 채널 신뢰가 깨진다(서명키 교체·공개키 재발급 릴리스가 필요해진다).
- **근거:** `git check-ignore -v dist/foo.zip kakaotalk-qt6-adblocker-windows-x64.zip update.json.new secrets/update_signing.key .qt6adb/x` → 모두 규칙 없음. 추적 파일에는 현재 키 물질이 없음(§3 확인).
- **반증 확인:** `*.exe`·`*.dll`·`target/`·`evidence/private/`·`*.log`는 커버됨을 확인. 그러나 ZIP·dist·key는 커버되지 않아 보호 장치가 불완전하다.
- **호출/영향 범위:** `new_release.ps1` §6 조립 단계(`dist/` 복사·ZIP 생성) 및 §4 서명 단계(`update.json.new` 생성·이동). `docs/RELEASE.md` §7의 경로 규칙과도 직접 연결.
- **권장 수정 방향:** `.gitignore`에 `dist/`·`*.zip`·`*.key`·`update.json.new`·`.qt6adb/` 추가. 키 파일명은 문서와 동일한 예시(`update_signing.key`)를 주석으로 명시.
- **필요한 회귀 테스트:** CI privacy 게이트에 `git status --porcelain` 기반 미추적 산출물 검사 추가는 과하므로, 대신 게이트에 `*.key`·`*.zip` 추적 검사를 기존 `KakaoTalk_Setup.exe` 행에 병기. 입력 조건: 더미 `.key`·`.zip` 파일을 커밋 시도 → 게이트 실패를 기대.

### [ISSUE-002] 복원 실패 안내 메시지의 스크립트명이 존재하지 않음

- **위치:** `crates/qt6-app/src/reflow.rs:97` (`ensure_running` 오류 문자열)
- **우선순위:** Low
- **신뢰도:** Confirmed
- **문제:** 내장 실행기 부재 시 `"build_reflow_helper.ps1 후 다시 빌드하세요"`라고 안내하지만, 해당 이름의 파일은 저장소에 없다. 실제 스크립트는 `scripts/build_native_reflow.ps1`이다.
- **발생 조건:** `target/reflow-helper/qt6-reflow.exe` 없이 릴리스 빌드 후 `--watch --apply` 계열 실행 시.
- **영향:** 사용자가 안내대로 해도 파일을 찾지 못해 복구에 한 단계가 더 든다. 릴리스 빌드 자체는 `build.rs`의 panic 메시지가 정확한 경로를 가리키므로 막히지 않는다.
- **근거:** `scripts/*.ps1` 목록 + `git grep 'build_reflow_helper|build_native_reflow'` 대조. 전자는 `reflow.rs:97` 1건만, 후자는 README·packaging·build.rs에서 정확히 사용.
- **반증 확인:** `build.rs:77`의 panic 메시지는 정확한 스크립트명을 가리키므로 빌드 시점 안내는 정상. 런타임 메시지만 어긋나 있다.
- **호출/영향 범위:** `ReflowRuntime::ensure_running` → watch 상주 시작 경로. 호출자는 `watch/session.rs`·`watch/round.rs`의 레이아웃 정리 단계.
- **권장 수정 방향:** 메시지 내 스크립트명을 `scripts/build_native_reflow.ps1`로 정정.
- **필요한 회귀 테스트:** 오류 문자열에 실제 존재하는 스크립트명이 포함되는지 검사하는 단위 테스트. 입력: `HELPER_BYTES` 비어 있는 조건(기존 테스트 패턴 재사용) → 기대: 오류 메시지가 `build_native_reflow.ps1`을 포함.

### [ISSUE-003] `new_release.ps1` 잔여 다듬기 3점 (오자·BOM 의존·검증 순서)

- **위치:** `scripts/new_release.ps1:66` / 파일 인코딩 / §4→§5 순서
- **우선순위:** Low
- **신뢰도:** Confirmed
- **문제:**
  1. 경고문에 `"계속하면旧 설치본"`처럼 일본어 한자 `旧`가 섞여 있다(의도: `구`). 공개키 불일치라는 중요한 분기에서 사용자에게 노출되는 문구다.
  2. 파일이 UTF-8 BOM에 의존한다. `§`(§2 참조)·`→` 문자 때문에 BOM 없이 Windows PowerShell 5.1 파서로 읽으면 8건 파싱 오류가 발생함을 before/after로 확인했다(현재 BOM 있음·파서 오류 0건). 향후 BOM을 떨구는 편집이 들어가면 스크립트 전체가 깨진다.
  3. `update.json`을 먼저 교체(§4 `Move-Item`)하고 나중에 검증(§5 `cargo test`)한다. 검증 실패 시 이미 양호했던 `update.json`이 덮여 있다. 서명 실패는 §4에서 대부분 걸러지지만(예제 종료 코드 확인), 프로세스 강제 종료 같은 틈새에서 부분 파일이 이동할 수 있다.
- **발생 조건:** (1) 키 교체 상황의 경고 출력 시. (2) BOM 제거 편집 후 PS 5.1 실행 시. (3) 서명 단계와 검증 단계 사이의 비정상 종료 시.
- **영향:** (1) 문구 신뢰도 저하. (2) 릴리스 스크립트 전체 불능. (3) 마지막 양호 매니페스트 복원에 수동 `git checkout` 필요.
- **근거:** 파일 직접 열람(66행), 파서 검사 전후 대조(8건→0건), §4→§5 순서 열람.
- **반증 확인:** (2)는 `Select-String` 기반 CI 검사가 없고, 릴리스 스크립트라 CI에서도 실행되지 않아 깨짐이 사전에 감지되지 않는다. (3)은 `cargo test`가 실패하면 throw로 중단되므로 게시까지는 이어지지 않는다(피해는 작업 트리 내 파일 상태에 한정).
- **호출/영향 범위:** 릴리스 절차 전용. 런타임 코드·업데이트 채널에는 영향 없음.
- **권장 수정 방향:** (1) `旧`→`구`. (2) 파일 선두에 BOM 유지 주석 추가 또는 비ASCII(`§`·`→`)를 ASCII(`Sec. 2`·`->`)로 교체해 BOM 의존 제거. (3) 교체 전 `update.json`을 `update.json.prev-<tag>.bak`로 백업하거나, 검증을 통과한 뒤 이동하도록 순서를 조정(테스트가 리포지토리 파일을 읽어야 하므로 백업 방식이 현실적).
- **필요한 회귀 테스트:** 스크립트 정적 검사 — 파서 오류 0건 + `旧` 등 CJK 오자 패턴 부재 + `update.json.prev` 백업 생성 확인. PS 5.1 파서 검사는 CI `windows-latest` 잡에서 `ParseFile`로 수행 가능.

## 5. Potential Functional Gaps

- **G1 (Likely Gap) 릴리스 도구의 자동 테스트 부재.** `sign_update` 예제와 `new_release.ps1`은 수동 검증(키 발급·서명 왕복·파서 검사)만 거쳤다. 예제는 `--generate-key` 출력 형식(`SECRET_B64=`·`PUBLIC_B64=`)이 `RELEASE.md`와 암묵적 계약인데, 형식이 바뀌면 스크립트 §2 파싱(`Substring(11)`)이 조용히 깨진다. 예제 출력 형식을 고정하는 테스트가 없다.
- **G2 (확인된 제한) 헬퍼 비정상 종료 후 업데이트 락 2시간.** `prepare_update`는 파일 락(`%TEMP%/qt6adb-update.lock`)으로 프로세스 간 직렬화하고, 2시간 이상 된 락만 회수한다. 헬퍼가 교체 확정 전 죽으면 그 사이 `--update`는 "이미 진행 중"으로 거부된다. 코드는 `acquire_update_lock`의 stale 회수로 방어하고 있으나(테스트 있음), 2시간 창은 길다. `RELEASE.md`에 이 제한과 수동 락 삭제 절차가 없다.
- **G3 (Confirmed 상태) 릴리스 산출물 5건 미커밋.** `docs/RELEASE.md`·`scripts/new_release.ps1`·`scripts/measure_performance.ps1`(수정)·`crates/qt6-app/examples/sign_update.rs`·`rust-toolchain.toml`이 작업 트리에만 있다. 분실·PC 교체 시 타 PC 릴리스 이야기가 무너진다. 이번 감사 기준으로는 코드가 아니라 절차 리스크로 기록한다.
- **G4 (추정) 혼합 줄바꿈.** `reflow.rs` CRLF, `log.rs` LF 등 파일별 개행이 섞여 있다. `new_release.ps1`의 Cargo.toml 버전 편집(`Set-Content`)이 LF 파일을 CRLF로 바꿀 수 있어 불필요한 diff가 생길 수 있다. 기능 영향은 없으며 추정으로만 기록한다.
- **G5 (추정) 비-Windows에서 `guard_single_instance` 무동작.** `instance.rs`의 가드는 `#[cfg(windows)]` 안이라 다른 OS에서는 아무 것도 막지 않는다. 프로젝트가 Windows 전용(종료 코드 2)이고 CI도 `windows-latest`이므로 범위 밖이지만, 저널 last-writer-wins가 OS를 가리지 않고 코드에 남아 있어 이식 시 재발한다.

## 6. Documentation Mismatches

- `crates/qt6-app/src/reflow.rs:97` — 오류 메시지의 `build_reflow_helper.ps1`은 존재하지 않는 이름이다(§[ISSUE-002]). 문서가 아니라 코드 내 사용자 안내 문구이므로 §4를 우선 적용한다.
- `scripts/new_release.ps1:66` — `旧` 오자(§[ISSUE-003]).
- 구 `PROJECT_AUDIT.md`(본 파일로 대체되기 전)의 "빌드 시에만 Python/PyInstaller/Frida" 표현은 현 트리와 맞지 않는다. 본체 빌드는 MSVC 네이티브 단일 EXE이며, Python·Frida는 `scripts/experimental/` 진단 도구 한정이다. 본 감사로 해당 기술을 대체한다.
- 불일치 없음(검증됨): README 종료 코드표·CLI 옵션표·에디션 표기(`2024`·`rust-toolchain.toml`), `packaging/README.md`의 산출물 목록, `RELEASE.md`의 테스트 필터명(`committed_update_json`·`verifies_signed_manifest_and_rejects_forgery` 실재 확인), 문서 상대 링크(4개 파일 전수 확인).
## 7. Recommended Fix Plan

### Phase 1 — Immediate

- `.gitignore`에 `dist/`·`*.zip`·`*.key`·`update.json.new`·`.qt6adb/` 추가 (ISSUE-001). 키 물질이 현재 없음을 확인한 지금이 가장 싸다.
- 미커밋 릴리스 산출물 5건의 커밋 검토 (G3). `git status` 기준 그대로 리뷰 후 단계적 스테이징.
- `reflow.rs:97` 메시지 정정 + `new_release.ps1:66` 오자 수정 (ISSUE-002·003). 동작 변경 없는 문구 수정.

### Phase 2 — Stability

- `new_release.ps1`의 BOM 의존 제거(비ASCII→ASCII) 및 `update.json` 교체 전 백업 (ISSUE-003). 파서 검사를 CI에 추가.
- `sign_update` 출력 형식 고정 테스트 + `new_release.ps1` 드라이런 모드 스모크(버전 파싱·키 대조까지만) 문서화 (G1).
- 업데이트 락 2시간 창의 `RELEASE.md` 문서화(수동 락 확인·삭제 절차) (G2).

### Phase 3 — Structural

- 개행 규칙 통일(`.editorconfig` 또는 `* text=auto` 수준) 및 Cargo.toml 편집의 개행 보존 (G4).
- 비-Windows 가드 정책 결정(지원 외 OS 조기 종료 vs no-op 유지) (G5).
- `update.json` 교체-검증 순서의 원자성 개선(임시 경로 검증 후 게시) (ISSUE-003-3의 근본 대책).

실제 코드는 수정하지 않는다(본 감사는 리포트만 작성).

## 8. Test Recommendations

- **Unit:** `reflow` 오류 메시지에 `build_native_reflow.ps1` 포함 검사(ISSUE-002). `read_seed` 형식 분기 검사: base64 32B·hex 64자·raw 32B·깨진 키(빈 파일·잘못된 길이) 각 입력 → 기대: 앞 3개 성공·복원값 일치, 마지막 실패+종료 코드.
- **Integration:** `sign_update --exe` → `parse_and_verify_manifest_with_key` 왕복 검사(키 발급→서명→검증, 위조 페이로드 거부 포함). G1 해소용.
- **End-to-End:** `--shadow --json` 실측(본 감사에서 `confirmed_ads=1, mutations=0` 확인) + `--watch --apply`→`--stop` 복원 사이클은 카카오톡 실행 환경에서만. `--update` 전체 사이클은 스테이징까지만(헬퍼 교체는 격리 환경).
- **Concurrency:** `ConfigMutex` 5초 경합(두 인스턴스 동시 `--watch` 시작 → 둘째는 종료 6), 업데이트 파일 락 stale 회수(가짜 오래된 락 → 획득 성공).
- **Regression:** 커밋된 `update.json` 임베디드 키 검증(기존 `committed_update_json_verifies_against_embedded_key` 유지) + CI privacy 게이트에 `*.key`·`*.zip` 행 추가 후 더미 파일로 실패 확인.
- **Platform-specific:** PS 5.1 `ParseFile`로 `scripts/*.ps1` 파싱 검사(CI `windows-latest`), MSVC 부재 환경에서 `build_native_reflow.ps1`의 오류 메시지 확인.

## 9. Final Assessment

| 영역 | 평가 | 근거 |
| :--- | :--- | :--- |
| Functional Correctness | Acceptable | 탐지·게이트·적용·복원·업데이트 경로를 코드·테스트·실측으로 확인. 잔여 3건은 Low 2 + Medium 1(위생). |
| Runtime Stability | Acceptable | 상주 뮤텍스·저널 영속·후크 세대 가드 확인, 강제종료 시 복원 공백은 설계상 문서화됨. |
| Data Integrity | Acceptable | 원자 교체+백업+해시 재검증, 저널·설정 자가치유, 사용자 데이터 미다룸. |
| Error Resilience | Acceptable | fail-closed 일관(미검증 빌드·서명·URL pin·만료). update lock 2h·move-before-verify는 Low. |
| Cross-platform Robustness | Acceptable | Windows 전용으로 명시·CI도 `windows-latest`. 비-Windows 가드 공백은 범위 밖(추정 기록). |
| Test Confidence | Acceptable | 전 스위트 녹색 + 실측 E2E 2건. 공백은 릴리스 도구 자동 테스트뿐. |

**실제로 먼저 수정할 문제 3개:**

1. `.gitignore`에 릴리스 산출물·비밀키 패턴 추가 (ISSUE-001)
2. 미커밋 릴리스 산출물 5건 커밋 검토 (G3)
3. `reflow.rs:97` 메시지 정정 + `new_release.ps1` 오자·BOM·백업 정리 (ISSUE-002·003)

### CodeGraph 또는 분석상의 한계

- 정적 호출 추적만 수행, 동적 레이스 재현은 하지 않음
- Win32 실측은 단일 세션·단일 빌드(26.9.2.447)에 한정
- 미커밋 파일을 포함한 트리 기준이므로 HEAD와의 차이는 `git status`·`git diff`로 별도 확인 필요

## 10. Merge Addendum — 원격 551ab83/e7212ab 병합 (2026-10-29)

본 감사가 끝난 뒤 원격 main의 두 커밋을 병합했다. 원격 작업(별도 세션)은
v0.1.4 기능 수정(상주 대기·백오프 재시도·GUI 마샬 수명·WM_ENDSESSION 복원·
저널 미복원 항목만 영속)과 PROJECT_AUDIT 전면 개정을 포함한다.
원격 감사(§0 후속 조치표)와 본 감사는 `reflow.rs` 스크립트명 오류를
각각 독립적으로 같은 정정(`scripts/build_native_reflow.ps1`)으로 확정했다.
병합 시 이쪽의 `missing_helper_message()` 추출 + 회귀 테스트 형태를 유지했다.

충돌 5건 해소 방침: `qt6-win32/src/lib.rs`(신규 `quit_requested`·
`set_end_session_handler` export 합집합), `README.md`(2024 Edition + MSVC 병기),
`reflow.rs`(원격 `ensure_running` idle 대기 + 이쪽 메시지 헬퍼),
`docs/PROVENANCE.md`(원격 §3.7 유지 + 이쪽 §3.8/v0.1.5로 번호 변경),
`PROJECT_AUDIT.md`(본문 유지 + 본 부록).

병합 후 재검증: `cargo fmt --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace`,
`cargo test -p qt6-app --example sign_update` 전부 통과.
원격 신규 경로(`ensure_running` idle 펌프·저널 영속 축소·업데이트 전 상주
종료)는 병합 트리에서 컴파일·테스트로 확인했으며, 장시간 상주·로그오프
실측 E2E는 미실행 상태로 남는다.
