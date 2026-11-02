# Project Audit — kakaotalk-qt6-adblocker

- 감사 일자: 2026-10-30 (UTC)
- 대상 트리: `0.1.8` + 미커밋 작업 포함 (시작프로그램 실효판정·자가복구·트레이 재시도 변경분)
- 감사 방식: 영역별 병렬 코드 감사(4개 영역, 전 크레이트 소스·테스트 직접 열람) + 본문 핵심 주장의 직접 재검증 + 게이트·테스트 실측
- 주의: CodeGraph MCP는 이 환경에 없어 사용하지 않았으며, 사용했다고 기술하지 않는다. ripgrep 상당 검색과 직접 파일 열람으로 대체했다.

## 0. 조치 현황 (2026-10-30, 본 감사 후속 수정 — 아래 커밋에 반영)

| 이슈 | 조치 |
| :--- | :--- |
| ISSUE-001 | `qtlive.c`: `data == NULL` 검사 + `qt_walk` SEH 래퍼(`RES_FENCE` 반환). MSVC 네이티브 빌드·셀프테스트 통과 |
| ISSUE-002 | heal 로그에서 실행경로 제거 (`startup healed (stale -> current)`) |
| ISSUE-003 | `mask_title` 완전일치로 변경 + 테스트 전환(접두·접미·채팅제목 마스킹 단언) |
| ISSUE-004 | 복원 타임아웃 시 헬퍼 kill+핸들 정리, `Drop` 비차단 분리 |
| ISSUE-005·G2 | 단발 복원에 `retire_stale_generations` 통일 + 퇴역 1회 보고 회귀 테스트 |
| ISSUE-006 | 헬퍼 `--sha256` 필수화(설치 경로) + handshake 상시화 + CLI 파싱 테스트 2건 |
| ISSUE-007 | 백업 해시 사이드카(`*.old.sha256`): 교체 시 기록·성공 시 정리, 롤백 강제 대조·중단 복구 경고 후 진행 + 테스트 4건 |
| ISSUE-008 | 기동 전 `--protocol-version` 대조(2초, 불일치 즉시 실패) |
| ISSUE-009 | `window_text` → `SendMessageTimeoutW`(200ms, 실패 시 빈 문자열) |
| ISSUE-010 | 데스크톱 바인딩을 트레이 창 생성 전으로 이동 + 결과 로그 |
| ISSUE-011 | busy 메시지 안내 문구 + stop 테스트 러너 감지 시 skip |
| G1 | `Engine::reset_respawn_circuit` + 명시 재적용·타깃 재시작 시 해제 |
| G3 | 다중 타깃 경고 로그(최저 pid 감시 유지) |
| G4 | Disabled 상태줄에 등록 경로 stale 병기 |
| G5 | 저널 저장 `fsync` |
| 문서 6건 | 기본 모드·CLI 표·뮤텍스명·LICENSE·게이트 경로·예제 테스트 정합화 |

### 2026-11-02 로그 분석 후속 (아래 커밋에 반영)

- 검토한 로그: `evidence/private`·`evidence/public`의 2026-10-28 실기 기록 전건. HWND 숨김·복원·재적용 PASS, 리플로우 목록 904→1030px 확장 확인, 에러 로그 없음. 단, 단일 버전(26.9.2.447)·100% DPI·단일 세션 범위이며 장시간 유지·DPI 변경·버전업 이후는 미검증.
- FIX-LOG-001 스냅샷 수집 순서 (`snapshot.rs`): 전역 512 truncate 후 PID 필터 → 타깃 광고창이 잘려 미차단. PID 필터 뒤에 타깃 보관 상한 적용, 초과분은 `incomplete` 보고(I06/I11). 탐색 깊이 4→6.
- FIX-LOG-002 서브트리 탐색 (`real.rs`): 깊이 0 노드 제목 미검사(한 겹만 깊어져도 토큰을 `없음`으로 오보고), 타임아웃을 빈 문자열로 취급. `window_text_opt`로 실패·빈 제목 구분, 깊이 0도 검사.
- 회귀 테스트 3건(구 코드에서 실패 확인 후 수정 적용): 타깃 외 600개 선열거 시 타깃 보관, 타깃 상한 초과 시 `incomplete`, 숨김 창 5홉 체인 깊이 검사.
- 게이트: `fmt`·`clippy -D warnings`·`cargo test --workspace`·`sign_update` 예제 전부 통과. 네이티브 헬퍼 재빌드+셀프테스트 통과, 릴리스 재빌드 후 새 바이너리 `--self-check` 정상(프로파일 ok, `bundled_runtime: true`).

## 1. Executive Summary

### 프로젝트 전체 상태

Windows 전용 Rust 네이티브 도구. 카카오톡 Qt6 베타(`KakaoTalkUI.exe`, 검증 빌드 26.9.2.447) 하단 광고 공간을 제거하고 채팅 목록을 확장한다. 5개 크레이트(`qt6-core` 순수 판정 / `qt6-win32` Win32 어댑터 / `qt6-engine` 상태 기계·저널·검증 / `qt6-app` CLI 진입점 / `qt6-updater` 셀프 업데이트 헬퍼)로 책임이 분리되어 있고, 관찰→판정→안전 게이트→적용→복원의 fail-closed 설계가 코드 전반에 일관되게 적용되어 있다.

### 전체 위험도

**Acceptable (배포 전 정리 필요).** 핵심 안전 설계(게이트·저널·원자 교체·서명 업데이트)는 견고하고 게이트가 녹색이다. 다만 타깃 프로세스 안에서 동작하는 네이티브 코드의 방어 공백 1건(High)과 개인정보·복원·업데이트 경로의 Medium 7건을 확인했다. 데이터 유실·대규모 장애로 이어지는 Critical은 없다.

### 가장 중요한 문제 5개

1. [ISSUE-001] Qt 리스트 역참조 경로 SEH 미적용 — 손상된 힙에서 타깃(카카오톡) 크래시 가능 (High / Likely)
2. [ISSUE-003] 제목 마스킹이 부분일치 우회로 채팅 제목 누출 (Medium / Confirmed)
3. [ISSUE-002] 시작프로그램 자가복구 로그에 실행경로(PII) 그대로 기록 — "제목·경로 미기록" 주장과 충돌 (Medium / Confirmed)
4. [ISSUE-007] 롤백·중단복구 경로의 백업 해시 미검증 (Medium / Confirmed)
5. [ISSUE-006] readiness handshake가 sha256 유무에 종속 (Medium / Confirmed)

### 데이터 손상/유실 가능성

사용자 데이터(채팅·설정)를 직접 다루지 않으므로 사용자 데이터 유실 가능성은 사실상 없다. 업데이트 교체는 rename-rename + 중단 복구 + 해시 재검증(정상 경로)으로 커버된다. 다만 롤백·복구 경로만 해시 검증이 없어 변조·부분 손상된 백업을 설치할 수 있다([ISSUE-007]). 저널은 원자 저장 + 손상 시 자가치유되나 `fsync`가 없어 전원 손실 시 최근분이 유실될 수 있다(치명적 오적용으로는 이어지지 않음).

### 가장 먼저 수정할 영역

네이티브 역참조 방어(`qtlive.c`), 진단 출력의 개인정보(마스크 규칙 + 자가복구 로그), 업데이트 롤백 경로의 해시 검증.

## 2. Project Understanding

### 프로젝트 목적

새 카카오톡 PC 베타(Qt6, `KakaoTalkUI.exe`) 하단 광고 공간을 제거하고 채팅 목록을 확장한다. 기본값은 네이티브 리플로우 + 트레이 상주이며, `--no-reflow`(외부 Win32 숨김만), `--shadow`(변경 없는 관찰) 대체 경로가 있다. 관리자 권한 불필요(asInvoker), 설치된 카카오톡·hosts·DNS·네트워크는 변경하지 않는다.

### 주요 entrypoint

- `crates/qt6-app/src/main.rs` — 얇은 컴포지션 루트. 파싱(`cli/`) → 프로파일 로딩(`runtime/profile.rs`) → 분기(`commands/`).
  종료 코드: 0 정상 / 2 지원 외 OS / 3 미검증 빌드 / 4 관찰 오류 / 5 복원 실패 / 6 권한·타깃 검증 실패.
- `crates/qt6-updater/src/main.rs` — 셀프 업데이트 헬퍼 (`--protocol-version` / `--recover` / 교체 실행).
- `crates/qt6-app/examples/sign_update.rs` — 오프라인 릴리스 서명 헬퍼.
- `scripts/new_release.ps1` — 릴리스 진입점 (기본 드라이런).

### 핵심 모듈

| 모듈 | 책임 |
| :--- | :--- |
| `qt6-core` | 순수 판정. `evaluate`/`signals`/`profile`/`graph`/`model`. I/O 없음 |
| `qt6-win32` | Win32 어댑터. `RealWin32`(읽기+`SW_HIDE`/`SW_SHOWNA`만) / `FakeWin32` / `hook`(WinEventHook) / `tray` / `process` / `startup`(실효판정) / `signature` / `single_instance` |
| `qt6-engine` | `Engine`(관찰→게이트→적용→복원) / `gate`(MutationsSafetyGate) / `journal`(복원 저널, 영속+자가치유) / `verifier`(해시·서명·시작시각) |
| `qt6-app` | `cli`+`runtime`(console/instance/target/profile/redact/suspend) / `commands`(watch 세션/라운드 포함) / `update`(서명 매니페스트·다운로드·스테이징) / `settings`·`log`·`config`·`reflow` |
| `qt6-updater` | 원자적 교체 트랜잭션(`transaction`) + 준비 handshake + 롤백·복구 |

### 데이터 저장 방식

`%APPDATA%\KakaoTalkQt6AdBlocker\` 아래에 저널 JSON(원자 저장, 스키마 버전, 손상 시 `.bak`), 설정 JSON, 1MB×3세대 회전 로그, `watch-stop.request`, `reflow-runtime\`(헬퍼·상태·`runtime.log`)를 둔다. 시작프로그램은 `HKCU\...\Run`(`KakaoTalkQt6AdBlocker`) + `StartupApproved\Run`에 등록하며, 실효 상태(Current/Stale/Disabled/Missing)를 판정해 UI 체크·토글·자가복구에 쓴다. 업데이트 중에는 `%TEMP%`에 스테이징 파일과 `qt6adb-update.lock`을 만든다.

### 외부 의존성

- 카카오톡 베타 프로세스(관찰·검증 대상, 수정 대상 아님. Reflow 모드에서는 내부 Qt 속성 변경용 헬퍼가 대상 프로세스에 로드됨)
- GitHub Releases(업데이트 매니페스트·아티팩트, ed25519 서명 + URL 핀 + 해시·크기 검증)
- Windows OS API(Win32, WinVerifyTrust, 레지스트리 HKCU Run, 트레이)

### 핵심 실행 흐름

`CLI 파싱 → 프로파일 로드 → 단일/설정 뮤텍스 → 타깃 탐색·검증(해시·서명·시작시각) → 후크+주기 재평가 → 게이트 판정 → 적용(SW_HIDE·저널 기록·영속 저장) → 종료/복원`

업데이트 흐름: `run_update → guard_single_instance → try_begin_update → check_for_update(서명 검증) → prepare_update(파일 락·헬퍼 해석·프로토콜 확인·스트리밍 다운로드+해시) → lock 인계 → helper spawn → 프로세스 종료 → 헬퍼가 원자 교체`

## 3. Audit Coverage & Limitations

### 실제 확인한 주요 모듈

- 전 크레이트 소스·테스트 직접 열람(영역별 분담, 본문 쟁점은 직접 재검증): `startup`(실효판정·등록/해제/승인키), `tray`(설치·재시도·ENDSESSION·펌프), `single_instance`, `hook`, `process`, `real`(서브트리 탐색), `desktop`, `signature`, `snapshot`, `main`·`modes`, watch `session`·`round`, `commands/startup`(heal·동기화), `stop`, `self_check`, `apply`·`restore`, `update/*`, `config`·`settings`·`log`·`reflow`, `gate`·`state`·`journal`·`verifier`, `transaction`·updater `main`·`lib`, `native/reflow` C 전체, `redact`·`target`·`suspend`·`instance`.
- 문서: `README.md`, `QT6_QUALITY_GATES.md`, `docs/RELEASE.md`·`ARCHITECTURE_AND_HANDOFF_PLAN.md`·`PROVENANCE.md`·`FEASIBILITY.md`, `packaging/README.md`, `scripts/dev_check.ps1`, `.github/workflows/*.yml`, 전 크레이트 `Cargo.toml`, `rust-toolchain.toml`. `CLAUDE.md`·`AGENTS.md`는 저장소에 없어 대조 불가.

### 실행한 테스트 (직접 실행)

- `cargo fmt --all -- --check` → 종료 0
- `cargo clippy --workspace --all-targets -- -D warnings` → 종료 0
- `cargo test --workspace` → exit 101. 내역: qt6-app lib 34 통과, bin 27 통과, `profile_cli` 4 통과 + 1 실패(`stop_without_...`, 45초 `STOP_WAIT` 타임아웃). 실패는 이 세션에 상주 감시기가 실행 중이라 단일 인스턴스 뮤텍스가 잡혀 있는 환경 문제이며, 수정 전 원본 트리(stash)에서도 동일하게 실패함을 확인했다(회귀 아님).
- `cargo test -p qt6-app --example sign_update` → 4 통과
- `cargo test -p qt6-core -p qt6-win32 -p qt6-engine -p qt6-updater` → 전부 통과 (core 18, win32 lib 22 + 통합 fake 3 + startup_state 5, engine 24, updater lib 5 + swap 25). 총 정적 테스트 약 172개.
- 읽기 전용 진단(임시 APPDATA): `--self-check` 종료 0, `--startup-status` 종료 0(`stale` 등록 표시).

### 확인하지 못한 환경/외부 서비스

- 실제 재부팅→로그온 자동시작 e2e, 장시간 상주·버전 드리프트 실측
- 타깃 프로세스 내 네이티브 헬퍼 동작·SEH·좀비 스레드 실측 (정적 감사만 수행)
- `Wow64`/짧은이름/`REG_EXPAND_SZ` 등 레지스트리 실기 동작 (읽기 전용 감사이므로 코드·테스트 기반 판정)
- 실제 GitHub Release 게시 경로

### CodeGraph 또는 분석상의 한계

- CodeGraph MCP 미사용(환경 부재). ripgrep 상당 검색 + 직접 열람으로 대체.
- 정적 감사为主. 아래 이슈의 심각도는 코드 경로 도달 가능성과 영향으로 산정했고, 런타임 재현까지 한 것은 아니다.

## 4. High-Risk Issues

### [ISSUE-001] Qt 리스트 역참조 경로의 SEH 미적용

- **위치:** `native/reflow/qtlive.c:114-126` (`qlist_items`), 호출자 `qt_walk` (`qtlive.c:253`)
- **우선순위:** High
- **신뢰도:** Likely
- **문제:** `qlist_items`는 QList의 `size`는 상한(`QLIST_MAX_ITEMS`, cap)으로 검사하지만 `data` 포인터의 유효성은 검사하지 않고 `memcpy(&items[i], data + i*8, 8)`로 직접 역참조한다. `qstring_copy`(`qtlive.c:145-161`)는 `data == NULL`을 검사하지만 이 함수는 NULL 검사조차 없다.
- **발생 조건:** 대상 Qt 힙이 손상되어 `data`가 무효 주소를 가리키는 경우. 페이로드는 대상 프로세스 안에서 실행되므로 접근 위반은 카카오톡 자체 크래시가 된다.
- **영향:** 타깃(카카오톡) 프로세스 크래시. 정상 상태에서는 도달하지 않는다.
- **근거:** 코드 직접 확인. 파일 내 `__try`는 `maintain_body` 호출부(`qtlive.c:553-555`)에만 있고 `qt_walk` 전체에는 SEH가 없다.
- **반증 확인:** `size` 상한 검사는 있으나 포인터 유효성 보호가 아니다. `live_class_name` 등 다른 경로는 `obj == NULL` 검사가 있다. 정상 힙에서는 문제없음.
- **호출/영향 범위:** `qt_walk` → `qlist_items`/`qstring_copy` → 상태 판단. 크래시 시 헬퍼 비정상 종료 → `reflow` 경로의 실패·백오프·잔재 처리로 흡수되나, 카카오톡 자체가 죽는 것은 막지 못한다.
- **권장 수정 방향:** `data == NULL` 검사 + `IsBadReadPtr` 성격의 사전 검증(또는 `qt_walk` 전체를 `__try`로 감싸고 실패를 불완전 관찰로 보고). 크기만이 아니라 포인터도 검증한다.
- **필요한 회귀 테스트:** 손상 QList 버퍼(`data=NULL`, 범위를 벗어난 size)에 대한 `qlist_items` 단위 테스트(네이티브 셀프테스트 패턴 `sha_selftest.c`·`marshal_selftest.c`에 추가). 입력: `{size=1, data=NULL}` → 기대: `-1` 반환, 크래시 없음.

### [ISSUE-002] 시작프로그램 자가복구 로그에 실행경로(PII) 그대로 기록

- **위치:** `crates/qt6-app/src/commands/startup.rs:110` (`heal_login_startup_if_wanted`)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** 복구 성공 시 등록 명령줄 전체(`"C:\Users\<사용자명>\..." --tray`)를 그대로 로그에 기록한다. `log.rs:1`의 "개인정보(창 제목·본문)는 기록하지 않는다" 주장 및 `inspect_build`의 경로 비공개 방침과 충돌한다.
- **발생 조건:** Missing·Stale 상태에서 상주가 시작될 때마다 1회 기록.
- **영향:** 사용자명 포함 절대경로가 로그 파일에 남아, 로그 공유 시 개인정보 노출.
- **근거:** 코드 직접 확인. 실패 분기(`startup heal failed`)는 결과만 기록해 대조적으로 안전하다.
- **반증 확인:** 로그 회전·권한으로 완화되지 않는다(파일 자체에 남음).
- **호출/영향 범위:** `WatchSession::begin` → `heal_login_startup_if_wanted` → `log_event`. 트레이 토글 등록 로그(`startup registered`)도 동일 패턴인지 함께 점검할 것.
- **권장 수정 방향:** 경로가 아니라 결과 상태만 기록 (`startup healed (stale -> current)`).
- **필요한 회귀 테스트:** `heal` 동작의 로그 캡처 테스트는 파일 부작용이 있어, 대신 로그 메시지를 만드는 순수 함수 분리 + 사용자명·드라이브 문자 미포함 단언 테스트.

### [ISSUE-003] 제목 마스킹이 부분일치 우회로 채팅 제목 누출

- **위치:** `crates/qt6-app/src/runtime/redact.rs:20-25` (`mask_title`), 테스트 `redact.rs:44-57`
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** KEEP 문자열을 `contains` 부분일치로 살리므로, "카카오톡"을 포함한 모든 제목(예: `카카오톡 - 홍길동과의 채팅`)이 통째로 `dump_tree`·`shadow` 출력에 남는다. 카카오톡 창 제목은 사실상 항상 "카카오톡"을 포함하므로 마스킹이 의도대로 동작하지 않는다. 테스트가 `prefix {keep} suffix` 통과를 고정하고 있어 회귀망이 오히려 누출을 보호한다.
- **발생 조건:** `--dump-tree`·`--shadow`·트레이 상태 출력에 채팅 상대 이름이 포함된 제목이 있는 경우.
- **영향:** 진단 출력 공유 시 채팅 상대 식별 정보 노출.
- **근거:** 코드·테스트 직접 확인.
- **반증 확인:** `--no-redact` 명시 opt-out과 무관하게 기본 마스킹이 뚫린다. 진단 식별자(클래스명 등)는 살려야 하므로 단순 전체 마스킹이 답이 아님.
- **호출/영향 범위:** `dump_tree`·`shadow`·툴팁/풍선 경로의 제목 출력 전부.
- **권장 수정 방향:** KEEP은 완전일치(또는 허용 목록의 접두 식별자)만 살리고 나머지는 마스킹. 테스트의 `prefix/suffix` 케이스를 차단 케이스로 전환.
- **필요한 회귀 테스트:** `mask_title("카카오톡 - 홍길동", true) == "***"`, `mask_title("카카오톡", true) == "카카오톡"` 단언.

### [ISSUE-004] reflow 복원 타임아웃 시 헬퍼 좀비 잔존

- **위치:** `crates/qt6-app/src/reflow.rs:315-343` (`stop_with`), `346-350` (`Drop`)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** 복원 응답 대기 15초 초과 시 `Err`만 반환하고 자식 프로세스를 kill하지 않으며 `self.child` 핸들도 유지된다. 다음 `ensure_running` 판정에 좀비 핸들이 영향을 준다.
- **발생 조건:** 헬퍼가 `restore-and-detach`에 15초 안에 응답하지 않을 때.
- **영향:** 좀비 헬퍼 잔존 + 후속 라운드의 상태 판단 오염. 종료 경로(`teardown`) 지연에도 기여.
- **근거:** 코드 직접 확인. 초기화 경로(`ensure_running` 30초)는 중단 시 `stop()`을 호출하나, 타임아웃 초과분은 kill이 없다.
- **반증 확인:** `try_wait` 폴링·트레이 펌프 유지는 있으나 프로세스 회수는 없음. 타임아웃 빈도는 낮음.
- **호출/영향 범위:** `run_reflow_step`·`handle_menu_restore`·`teardown` → `stop_with`/`stop`/`Drop`(`Drop`은 최대 15초 블로킹).
- **권장 수정 방향:** 타임아웃 시 자식 kill 후 핸들 정리. `Drop`에서는 대기 없이 분리(detach)하고, 대기는 명시적 `stop` 호출자에게 맡긴다.
- **필요한 회귀 테스트:** 응답 없는 가짜 자식(또는 모의 `Child`)에 대한 `stop_with` 타임아웃 테스트. 입력: 영원히 살은 자식 → 기대: `Err` + 핸들 `None` + 프로세스 종료 확인.

### [ISSUE-005] 저널 NotOwned 항목 미종결로 복원 보고 반복·파일 팽창

- **위치:** `crates/qt6-engine/src/journal.rs:297-306` (`restore_all`), `save` (`journal.rs:170-190`)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** pid·시작시각 불일치(`NotOwned`) 분기는 `restored=true`를 표시하지 않고 보고만 한다. `save()`는 미복원 항목만 영속하므로, 세대 교체가 반복되면 같은 NotOwned 항목이 단발 `--off`/`--restore` 실행마다 다시 저장·재보고되고 저널이 팽창한다.
- **발생 조건:** 타깃 재설치·PID 재사용 등으로 세대가 바뀌고 단발 복원을 반복 실행할 때.
- **영향:** 저널 팽창 + 매번 동일한 미복원 보고. 오적용은 아니다.
- **근거:** 코드 직접 확인. `AlreadyGone`·비가시 분기는 `restored=true`로 종결하는 것과 대조적이다.
- **반증 확인:** 상주 경로(`session.rs`)는 `retire_stale_generations`로 구세대를 정리하나, 단발 경로(`restore.rs:34-38`)는 `prune_dead_entries`만 호출하고 retire를 호출하지 않아 이 문제가 남는다.
- **호출/영향 범위:** `run_restore`(단발) → `Engine::restore` → `restore_all` → `save_journal`.
- **권장 수정 방향:** `NotOwned`도 종결 표시하거나(재보고 방지), 단발 복원에도 `retire_stale_generations`를 호출해 세대 퇴역 경로를 통일한다.
- **필요한 회귀 테스트:** pid 불일치 저널에 대한 `restore_all` 2회 호출 테스트. 입력: 구세대 항목 → 기대: 2회차 보고에서 중복 NotOwned 없음(또는 retire로 정리됨).

### [ISSUE-006] readiness handshake가 sha256 유무에 종속됨

- **위치:** `crates/qt6-updater/src/main.rs:156-161`, `crates/qt6-updater/src/lib.rs:54-55`, `lib.rs:309-331`
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** `readiness_timeout`이 `sha256` 인자 존재 시에만 60초로 설정되고, `lib.rs:54-55`는 `None`이면 handshake 없이 단순 spawn한다. `update_executable_with`도 `expected_sha256`이 `None`이면 대체 파일 해시 검증을 건너뛰고(`lib.rs:309`) 그대로 commit한다. 즉 sha256 없는 수동 호출은 미검증 설치 + 준비 확인 없는 교체가 성공 처리될 수 있다.
- **발생 조건:** `--sha256` 없는 헬퍼 직접 호출. 정상 업데이트 흐름(매니페스트에 sha256 필수)에서는 노출되지 않는다.
- **영향:** 검증 우회 설치 경로. 도달은 수동 호출로 제한.
- **근거:** 코드 직접 확인.
- **반증 확인:** 정상 흐름의 매니페스트 검증·`prepare` 이중 검증과 무관한 별도 진입 조건이다.
- **호출/영향 범위:** updater `main` → `update_executable_with` → `commit` + `launch_verified`.
- **권장 수정 방향:** sha256 없는 호출을 거부하거나, handshake 타임아웃을 sha256과 분리된 필수 인자로 만든다.
- **필요한 회귀 테스트:** `expected_sha256: None` + `readiness_timeout: None` 호출 테스트. 기대: `ReplaceFailed` 계열 거부(또는 명시적 경고 후 중단).

### [ISSUE-007] 롤백·중단복구 경로의 백업 해시 미검증

- **위치:** `crates/qt6-updater/src/transaction.rs:217-265` (`restore_previous_version`), `crates/qt6-updater/src/lib.rs:226-240` (`recover_interrupted_swap`)
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** 스테이징 교체 경로(`prepare`+`commit` 이중 해시 검증)와 달리, 롤백·복구 경로는 백업 바이트를 해시 검증 없이 설치 위치로 이동한다(`rename` 직접 이동 포함). 백업 변조·부분 손상을 걸러내지 못한다.
- **발생 조건:** 롤백·복구 실행 시 백업이 손상·변조된 경우. 호출 전 앱 종료가 전제라 노출은 제한적.
- **영향:** 손상된 바이너리 설치. 서명 검증도 이 경로에는 없다.
- **근거:** 코드 직접 확인. `restore_previous_version`의 길이>0 검사는 존재하나 해시 검사는 없다.
- **반증 확인:** `PreparedInstall`의 이중 검증과 대조된다. 백업 생성 시점의 해시 기록이 없어 사후 검증 기반이 없음.
- **호출/영향 범위:** `--recover`·롤백 호출자 → 백업 이동 → 설치.
- **권장 수정 방향:** 교체 성공 시 설치본 해시를 별도 파일에 기록하고, 롤백·복구 시 대조. 불일치면 중단하고 수동 복구 안내.
- **필요한 회귀 테스트:** 변조된 백업(1바이트 변경)에 대한 `restore_previous_version` 테스트. 기대: `RollbackFailed`, 설치본 불변.

### [ISSUE-008] reflow 헬퍼 기동에 프로토콜 버전 협상 없음

- **위치:** `crates/qt6-app/src/reflow.rs:255-271` (spawn 인자), 대조 `crates/qt6-app/src/update/staging.rs`의 `verify_helper_protocol`
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** updater 경로는 `HELPER_PROTOCOL`을 엄격 대조하지만, reflow 헬퍼 기동은 `--protocol-version` 대조 없이 `--apply --hold ...`로 바로 실행한다. 구형 헬퍼가 남아 있으면 프로토콜 불일치가 상태 파일 실패로만 드러나고 사전 거부 메시지가 없다.
- **발생 조건:** `reflow-runtime/`에 구버전 해시 헬퍼가 남아 있고 새 바이너리가 뜨는 경우(해시 파일명이라 보통은 분리되나, 동일 해시 재사용 시나리오).
- **영향:** 원인 불명의 초기화 실패·30초 대기 후 백오프. 진단은 `runtime.log`로 가능.
- **근거:** 코드 직접 확인.
- **반증 확인:** 헬퍼 파일명이 내용 해시라 버전 섞임 빈도는 낮다.
- **호출/영향 범위:** `ensure_running` → 기동 → 상태 폴링 실패 → `record_reflow_failure` → 백오프.
- **권장 수정 방향:** updater와 동일한 프로토콜 대조를 기동 직후에 수행하고, 불일치면 즉시 명확한 에러로 종료.
- **필요한 회귀 테스트:** 프로토콜 불일치 헬퍼 스텁에 대한 `ensure_running` 테스트. 기대: 30초 대기 없이 즉시 프로토콜 오류.

### [ISSUE-009] 서브트리 탐색에 행걸림 창 타임아웃 가드 없음

- **위치:** `crates/qt6-win32/src/real.rs:25-29` (`window_text`), `136-156` (`subtree_title_match`)
- **우선순위:** Medium
- **신뢰도:** Likely
- **문제:** `window_text`가 `GetWindowTextW`를 직접 호출한다. 타 프로세스 소유 창에는 크로스 프로세스 `WM_GETTEXT`가 전송되므로, 응답 없는(행걸림) 창이 있으면 수 초 블로킹될 수 있고 타임아웃(`SendMessageTimeout`) 가드가 없다. 매 라운드 스냅샷이 정체되면 후크·디바운스 설계와 무관하게 틱이 밀린다.
- **발생 조건:** 열거된 창 중 행걸림 프로세스 창이 서브트리 탐색에 걸릴 때.
- **영향:** watch 라운드 정체. `MAX_SUBTREE_VISITS`(8192) 상한은 호출 횟수만 제한하고 단건 블로킹은 막지 못한다.
- **근거:** 코드 직접 확인.
- **반증 확인:** budget(`*budget`)·깊이 제한은 있으나 시간 제한이 아니다. 정상 창에서는 즉시 반환.
- **호출/영향 범위:** 매 라운드 `collect_snapshot` → 서브트리 탐색.
- **권장 수정 방향:** `SendMessageTimeoutW` 기반 읽기(예: 200ms) + 타임아웃 시 해당 서브트리 건너뜀(불완전 표시).
- **필요한 회귀 테스트:** Win32 통합 특성상 단위 테스트는 어렵고, 행걸림 창 픽스처 대상 수동 측정(라운드 시간 예산 초과 여부)을 권장. 자동 테스트는 `FakeWin32`에 지연 백엔드를 넣어 예산 초과 시 불완전 보고를 단언.

### [ISSUE-010] 데스크톱 바인딩이 트레이 창 생성 뒤에 호출됨

- **위치:** `crates/qt6-app/src/commands/watch/session.rs:104` (트레이 설치) → `:162` (`ensure_default_desktop`, 결과 무시)
- **우선순위:** Medium
- **신뢰도:** Likely
- **문제:** `SetThreadDesktop`은 스레드가 창을 만든 뒤에는 실패하므로, 트레이 창 생성 이후 호출은 정상 경로에서 사실상 무효이고 `Err`도 무시된다(`let _`). 서비스·샌드박스 세션 보호 의도가 달성되지 않는다. 후크 워커 스레드에서는 이 호출 자체가 없다.
- **발생 조건:** 기본이 아닌 데스크톱·세션에서 실행될 때.
- **영향:** 창 열거가 빈 목록을 반환할 수 있는 환경에서 보호 없음. 일반 로그온 세션에서는 무영향.
- **근거:** 코드 순서 직접 확인 + Win32 문서화된 동작.
- **반증 확인:** 일반 데스크톱에서는 바인딩 불필요라 정상 동작한다.
- **호출/영향 범위:** `WatchSession::begin` 시작 순서. 후크 스레드(`spawn_hook_thread`)는 바인딩 없음.
- **권장 수정 방향:** 트레이 창 생성 전(또는 후크 스레드 시작 시점)으로 이동하고 실패를 로그·상태에 남긴다.
- **필요한 회귀 테스트:** 순서 회귀를 막는 정적 테스트는 어려우므로, 시작 로그에 바인딩 결과(`ok`/실패 사유)를 남기고 자가진단에 노출한다.

### [ISSUE-011] 상주 중 CLI 단발 적용이 항상 busy로 거부됨 (테스트 취약성 포함)

- **위치:** `crates/qt6-app/src/commands/watch/session.rs:69-77` (`ConfigMutex` forget 보유), `crates/qt6-app/src/commands/apply.rs:24` (5초 후 busy 종료), `crates/qt6-app/tests/profile_cli.rs:25-43`
- **우선순위:** Medium
- **신뢰도:** Confirmed
- **문제:** (a) watch 세션이 `ConfigMutex`를 세션 전체 보유하므로, 감시기 실행 중 별도 `--apply`는 5초 대기 후 항상 종료 코드 6으로 거부된다. 저널 경합 방지 설계이나, 감시 중 CLI 단발 적용이 항상 거부됨을 문서·에러문에 명시하지 않았다. (b) `stop_without_running_watcher_reports_and_leaves_no_request` 테스트는 "이 세션에 상주 감시기가 없다"를 전제하지만, 격리 수단(APPDATA 분리)이 세션 뮤텍스를 격리하지 못해 감시기 실행 중이면 45초(`STOP_WAIT`) 대기 후 실패한다. 본 감사 실행에서 46.37초 만에 실패했고, 수정 전 원본 트리에서도 동일 실패(환경 문제, 회귀 아님)를 확인했다.
- **발생 조건:** (a) 감시기 실행 중 CLI `--apply`. (b) 감시기가 켜진 머신에서 테스트 실행.
- **영향:** (a) 사용자 혼란(에러문에 "감시기가 동작 중" 안내 부재). (b) CI/로컬 게이트의 flaky 실패.
- **근거:** 코드 직접 확인 + 원본 트리 대조 실행으로 환경성 입증.
- **반증 확인:** 뮤텍스 보유는 의도된 설계이나, 안내·테스트 격리는 빠져 있다.
- **호출/영향 범위:** 상주·단발·진단 프로세스 간 설정 트랜잭션 직렬화 전체.
- **권장 수정 방향:** (a) busy 종료 메시지에 "상주 감시기가 설정 중 — `--stop` 후 재시도" 안내 추가. (b) 테스트를 뮤텍스 보유 여부 사전 확인 후 skip하거나, 테스트 전용 뮤텍스명으로 격리.
- **필요한 회귀 테스트:** 뮤텍스 보유 상태에서 `--apply` 실행 시 종료 코드 6 + 안내 문구 단언 테스트(격리된 뮤텍스 사용).

## 5. Potential Functional Gaps

- **G1 (Confirmed Gap, Low) respawn 차단기 세션 래치.** `state.rs:138-152`는 차단기를 `true`로만 세팅하고 `false` 복귀 경로가 없다(`= false`는 초기화 `state.rs:88`뿐). 저널 타격 이력은 시간 윈도우로 소멸해도 bool은 유지되므로, 레거시(`--no-reflow`) 경로에서는 트립 후 세션 내내 mutation이 중단된다. fail-closed라 안전 방향이며, 메뉴 재적용(`plan_round`)도 래치를 풀지 않아 복구는 감시 재시작뿐이다. 기본 reflow 경로는 `reflow_retry` 백오프(명시적 재적용으로 해제)를 쓰므로 영향 없음.
- **G2 (Confirmed Gap, Low) 단발 복원의 세대퇴역 누락.** `restore.rs:34-38`은 `prune_dead_entries`만 호출하고 `retire_stale_generations`(호출은 watch `session.rs`뿐)를 호출하지 않는다. [ISSUE-005]의 한 원인이며, 퇴역 경로 통일이 수정이다.
- **G3 (Likely Gap, Low) 복수 타깃 PID 중 하나만 감시.** `target.rs:7-13`은 `find_pids_by_name` 결과 중 최저 PID 1개만 본다. `KakaoTalkUI.exe`가 2개 이상이면 나머지는 감시·복원 범위 밖. 단일 실행이 정상이므로 빈도 낮음.
- **G4 (Likely Gap, Low) Disabled 판정이 Stale 복구를 가림.** `startup.rs:105-120`은 Disabled를 Stale보다 먼저 판정한다. 비활성화+경로이동이 겹치면 Disabled로 보고되고 heal 대상에서 제외돼, 사용자가 다시 켜기 전까지 깨진 경로가 남는다. 재부팅 미실행 자체는 Disabled 상태라 발생하지 않으나 복구가 지연된다.
- **G5 (Likely Gap, Low) 저널 원자저장의 내구성(fsync) 공백.** `journal.rs:170-190`은 tmp+rename이나 파일 `sync_all`·디렉터리 fsync가 없다(같은 파일의 `synced_copy`는 수행). 전원 손실 시 최근 저널 유실 후 빈 저널로 자가치유되며, 치명적 오적용으로는 이어지지 않는다.
- **G6 (추정) 업데이트 확인 스레드 패닉 시 단일비행 플래그 고착.** `round.rs:522-535` 백그라운드 확인 스레드가 `check_for_update` 패닉 시 `end_update()`에 도달하지 못하면 이후 확인·`--update`가 영구 거부될 수 있다. 패닉 경로 미관측이므로 추정으로만 기록한다.
- **검토 후 제외(반증됨):** `gate.decide()`의 `profile_allows_mutation` 미참조 — P3 "검증+명시승인" 경로의 의도된 설계이며 `apply.rs:35-39` 경고+감사 기록이 있다. 낡은 백업 선삭제(`transaction.rs:161-180`) — 설치본 보존이라 원자성 위반 아님. 릴리스 빌드의 헬퍼 미빌드 panic(`build.rs:74-78`) — 의도된 fail-fast. injector 원격 op 타임아웃 누수 — 주석에 명시된 의도적 선택(크래시보다 누수). `ConfigMutex` `WAIT_ABANDONED` 인수·스냅샷 512 상한·후크 교체 과도기 — 도달·영향이 극히 낮아 제외.

## 6. Documentation Mismatches

없다고 하지 않는다 — 다음 불일치를 확인했다.

- **기본 실행 모드 문서-코드 정반대 (안전 관련, 우선 수정).** `docs/ARCHITECTURE_AND_HANDOFF_PLAN.md:44-45`·`192`·`FEASIBILITY.md`는 기본 모드가 `--shadow`(변경 0건)라고 기술한다. 실제 `modes.rs:27-37`은 bare 실행을 `watch+apply`로 전환하고, `README` 즉시적용·`--self-check`의 `default_mode:layout-reflow`와 일치한다. 안전 불변조건 문서가 코드와 정반대이므로 아키텍처 문서의 해당 절을 고쳐야 한다.
- **`--self-check` 종료 코드 주장과 코드 불일치.** `docs/RELEASE.md:77-78`은 타깃 부재 시 종료 6이라 주장하지만, `self_check.rs:7-60`은 종료 코드를 호출하지 않아 항상 0이다.
- **아키텍처 문서의 크레이트·CLI 목록 노후화.** `ARCHITECTURE §1.1`은 크레이트 4종·구 경로를 적고 있으나 실제 5종(`qt6-updater` 누락)이며, `§5` CLI표에 `--watch`·`--stop`·`--tray`·`--update`·등록 명령이 빠져 `args.rs`와 불일치한다.
- **PROVENANCE 노후 서술 2건.** `docs/PROVENANCE.md:27`의 뮤텍스명은 `KakaoTalkQt6AdBlockerSingleInstanceMutex`라 적었으나 실제 상수는 `Local\KakaoTalkQt6AdBlockerSingleInstance`(`single_instance.rs:15`). 같은 파일의 "루트 LICENSE 없음" 취지 서술(`§2`)은 현재 루트 `LICENSE`(MIT, 1066B)와 맞지 않고, `config.rs:22-26` 주석의 "공개키 미발급(빈 문자열)"도 실제 `UPDATE_PUBLIC_KEY_B64`가 채워진 상태와 맞지 않는다.
- **품질게이트의 경로 서술 오류.** `QT6_QUALITY_GATES.md:216`은 `cargo` 명령을 각 프로젝트 `rust/` 폴더에서 실행하라 명시하나, 저장소에 `rust/` 디렉터리는 없고 루트 `Cargo.toml` 워크스페이스가 정답이다.
- **빌드 가이드의 예제 테스트 누락.** `README.md:177-178`의 전체 테스트 안내는 `cargo test --workspace`만 적고 있으나, `dev_check.ps1`·CI가 추가로 돌리는 `sign_update` 예제 테스트(4건)가 빠져 있다. 동일 사유로 `.github/workflows/release.yml:39-40`도 예제 테스트를 빠뜨려 CI와 릴리스 검증 범위가 다르다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

- `qtlive.c` 포인터 검증 + SEH ([ISSUE-001]). 타깃 크래시로 직결되는 유일한 High.
- 진단 개인정보 2건 ([ISSUE-002] 로그 상태문구, [ISSUE-003] 마스크 규칙+테스트 전환).
- 롤백·복구 해시 검증 기반 마련 ([ISSUE-007]) + sha256 없는 헬퍼 호출 거부 ([ISSUE-006]).
- 문서 긴급 2건: 기본 모드 정반대 서술, `--self-check` 종료 코드.

### Phase 2 — Stability

- reflow 타임아웃 kill·핸들 정리 + `Drop` 블로킹 제거 ([ISSUE-004]).
- 저널 NotOwned 종결 + 단발 복원 retire 통일 ([ISSUE-005], G2).
- reflow 프로토콜 사전 대조 ([ISSUE-008]).
- `GetWindowTextW` 타임아웃 읽기 ([ISSUE-009]), 데스크톱 바인딩 순서 ([ISSUE-010]).
- CLI busy 안내 문구 + stop 테스트 격리 ([ISSUE-011]).
- respawn 래치 해제 조건(G1: 메뉴 명시 재적용 시 해제 등 fail-closed 유지선에서).

### Phase 3 — Structural

- ARCHITECTURE·PROVENANCE·QT6_QUALITY_GATES·README·release.yml 문서 정합화.
- 저널 fsync(G5), 업데이트 락 창 문서화, 네이티브 셀프테스트 확충(`qlist_items` 손상 입력 등).
- 실제 코드 수정 없이 수행(본 감사는 리포트만 작성).

## 8. Test Recommendations

- **Unit:** `qlist_items` 손상 입력(`data=NULL`, 초과 size) → `-1`, 크래시 없음. `mask_title` 차단 케이스 전환. `restore_all` 2회 호출 중복 NotOwned 없음. `expected_sha256: None` 호출 거부. 변조 백업 `restore_previous_version` → `RollbackFailed`·설치본 불변.
- **Integration:** 서명 왕복(이미 `verifier`·`swap`에 존재, 유지) + 프로토콜 불일치 헬퍼 스텁 `ensure_running` 즉시 오류. `ConfigMutex` 보유 중 `--apply` → 종료 6 + 안내 문구.
- **End-to-End:** `--shadow --json` 실측(광고 탐지·mutations 0) + `--watch --apply`→`--stop` 복원 사이클은 카카오톡 실행 환경에서만. `--update`는 스테이징까지만(헬퍼 교체는 격리 환경).
- **Concurrency:** 상주 중 `--apply` busy(종료 6), 업데이트 락 stale 회수(가짜 오래된 락 → 획득 성공).
- **Regression:** 커밋된 `update.json` 임베디드 키 검증 유지 + CI privacy 게이트 유지 + `startup_state` 5건(본 트리 신규) 유지.
- **Platform-specific:** PS 5.1 `ParseFile`로 `scripts/*.ps1` 파싱 검사(CI `windows-latest`), MSVC 부재 시 `build_native_reflow.ps1` 오류 메시지 확인.

## 9. Final Assessment

| 영역 | 평가 | 근거 |
| :--- | :--- | :--- |
| Functional Correctness | Acceptable | 탐지·게이트·적용·복원·업데이트 경로를 코드·테스트로 확인. 잔여 11건은 High 1 + Medium 10(기능 장애보다 방어·정보·복구 공백). |
| Runtime Stability | Acceptable | 상주 뮤텍스·저널 영속·후크 세대 가드 확인. 좀비([ISSUE-004])·라운드 정체([ISSUE-009])는 조건부이며 치명 경로 아님. |
| Data Integrity | Acceptable | 원자 교체+백업+이중 해시 검증(정상 경로), 저널·설정 자가치유. 롤백 경로 미검증([ISSUE-007])이 유일한 구멍. |
| Error Resilience | Acceptable | fail-closed 일관(미검증 빌드·서명·URL pin·만료). handshake 조건부([ISSUE-006])·프로토콜 무협상([ISSUE-008])은 수동·구버전 조건에서만 노출. |
| Cross-platform Robustness | Acceptable | Windows 전용으로 명시·CI도 `windows-latest`. 비-Windows 가드는 종료 코드 2로 일관. |
| Test Confidence | Acceptable | 정적 약 172개 전부 녹색(환경성 1건 제외하고 직접 재확인). 공백은 네이티브 손상 입력·Win32 통합·장시간 상주 실측. |

**실제로 먼저 수정할 문제 3개:**

1. `qtlive.c` 리스트 역참조 방어 ([ISSUE-001]) — 타깃 크래시 방지.
2. 진단 개인정보 2건 ([ISSUE-002] + [ISSUE-003]) — 로그·출력 공유 시 노출.
3. 롤백·복구 해시 검증 ([ISSUE-007]) — 업데이트 채널 신뢰의 마지막 구멍.
