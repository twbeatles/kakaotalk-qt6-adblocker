# CLAUDE.md — kakaotalk-qt-adblocker

카카오톡 PC 최신 정식 버전(Qt6, `KakaoTalkUI.exe`) 전용 초경량 광고 차단기.
Windows 10/11 64-bit 전용 Rust 워크스페이스 + C 네이티브 리플로우 헬퍼.
원본 바이너리·시스템 설정 무변조, 관리자 권한 불필요, 종료 시 원복이 제품 약속이다.

## 빠른 명령어

```powershell
cargo test --workspace                                   # 전체 테스트 (필수)
cargo fmt --all -- --check                               # 포맷 검사 (필수)
cargo clippy --workspace --all-targets -- -D warnings    # 린트 (필수)
cargo test -p qt6-app --example sign_update              # 릴리스 서명 예제 테스트
.\scripts\build_native_reflow.ps1                        # 네이티브 헬퍼 빌드 (네이티브 변경 시)
.\target\reflow-helper\qt6-reflow.exe --protocol-version # 반드시 qt6-reflow/3
.\target\reflow-helper\qt6-reflow.exe --test-gates       # 헬퍼 펜스 셀프테스트
```

Rust 툴체인: `rust-toolchain.toml` (버전 고정, minimal + rustfmt/clippy).
버전을 올릴 때는 `.github/workflows/ci.yml`·`release.yml`의 값도 함께 바꾼다.
네이티브 빌드에는 MSVC가 필요하다.

## 아키텍처

```text
main.rs (CLI 분기, 종료 코드 0~6)
  → commands/watch|apply|restore|stop|update_cmd (명령 핸들러)
    → runtime 가드 (guard_single_instance → ConfigMutex → discover_target_pid → verify_current_build)
      → engine (gate → journal) 또는 reflow (ReflowRuntime → 헬퍼 프로세스)
```

- `crates/qt6-core` — 순수 모델·판정. I/O 금지.
- `crates/qt6-win32` — Win32 백엔드(`RealWin32`/`FakeWin32`), 뮤텍스, 트레이, 시작프로그램.
- `crates/qt6-engine` — 안전 게이트(`gate.rs`), 타깃 검증(`verifier.rs`),
  적용·복원 상태기계 + 저널(`state.rs`, `journal.rs`).
- `crates/qt6-app` — CLI·상주 세션·리플로우 생명주기·업데이트 채널·설정·종료 보고.
- `crates/qt6-updater` — 설치 경로별 배타 락, 검증된 백업 및 실행 이미지 잠금 시 복구 가능한 교체.
- `native/reflow` — C 헬퍼. 대상 프로세스에 주입 후 펜스 통과 시에만 QML 정리.

## 반드시 지켜야 할 불변조건

- 레거시 HWND 변경은 `MutationSafetyGate`(`crates/qt6-engine/src/gate.rs`)와
  `Engine::apply`를 거치고, 복원 근거를 먼저 영속화한다.
  기본 리플로우는 별도 대상 검증 및 네이티브 구조·기하 검증을 거친다.
- 복원은 자신이 숨긴 창만. 소유권 확인 = PID + 프로세스 시작시각 + 윈도우 식별자 + 클래스/owner.
- 저널을 읽는 모든 진입점(`apply` 단발·`restore`·상주 재탐색·종료)은
  `Engine::prepare_generation`을 먼저 호출한다 (호출자별 개별 정리 금지 — ISSUE-001 재발 방지).
- `record_hide`/`bind_identity`의 중복·식별 키는 `(hwnd, pid, process_start)` 전체다.
- 단일 인스턴스·설정 뮤텍스는 `Global\` 우선, 실패 시 `Local\` 폴백(`MutexScope` 기록).
  공유 APPDATA에는 배타 파일 핸들을 추가로 유지한다. 복원 저널 읽기 오류와 스키마 오류는 덮어쓰기 전에 전파한다.
- 비 Windows 타깃은 변경 명령을 종료 코드 2로 거부한다. 플랫폼 분기는 `#[cfg(windows)]`로 명시.

## 런타임 메모

- 종료 코드: 0=정상, 2=미지원 OS, 3=미검증 빌드, 4=관찰 오류, 5=복원 실패,
  6=권한·잠금 실패, 대상 미실행 또는 대상 검증 실패.
- 상태 파일: `%APPDATA%\KakaoTalkQt6AdBlocker\` (`qt6_settings.json`, `restore_journal.json`,
  `watch-stop.request`, `watch-exit.result`, `reflow-runtime/`).
- 업데이트는 고정 GitHub Releases URL과 ed25519 서명을 사용한다. 업데이터 프로토콜 3은
  배타 락 핸들 인계, 준비 승인 전 중단 복구, 백업 해시 검증을 적용한다.
  인접 헬퍼의 호환 검사 실패 시 내장 헬퍼를 시도한다. 수동 복구에는 최신 ZIP의 독립 헬퍼를 쓴다.
- 강제 종료(OS 종료·로그오프·작업 관리자) 시 복원이 중단될 수 있다:
  `teardown`은 잠정 미확인을 먼저 남긴다. 강제 종료 신호부터 계산한 남은
  시간(`FORCED_CLOSE_WAIT`) 안에서 리플로우 응답을 기다린 뒤 최종 결과를 기록한다.
  `--stop`은 자기 요청과 일치하는 결과 파일로 복원을 확인한다.
  다음 실행의 잔재 감지 + 카카오톡 재시작으로 자가 치유된다. README에 고지되어 있다.
- 대상은 현재 로그인 세션의 카카오톡만 고른다(`rank_session_targets`). 그 안에 2개 이상이면
  1개만 관리하고 트레이에 알린다. 생존 판정(`try_process_ids`)은 모든 세션을 본다.
- 절전 복귀·잠금으로 메인 콘텐츠가 재생성되면 헬퍼는 계보 상실 경로에서만 복원을 최대 8초 재시도한다
  (`RESTORE_SETTLE_MS` < `RESTORE_WAIT`). 같은 세대의 `RESTORE_FAILED`·`REIDENTIFY_REQUIRED` 잔재는
  헬퍼의 적용 전 게이트에 맡겨 재적용한다. `no-main-content`(잠금·로그인 화면)와 최소화된 창은
  실패로 세지 않고 대기한다 (PROJECT_AUDIT ISSUE-032~034).
- 디버그 빌드는 내장 리플로우 헬퍼가 없다(`bundled_runtime: false`):
  기본 경로 확인은 릴리스 빌드 또는 네이티브 선빌드 뒤에 한다.

## 문서 포인터

- `QT6_QUALITY_GATES.md` — 독립 오라클·품질 게이트 정의. `PASS`는 실측 근거 필수,
  synthetic fixture만으로 실기 성공을 주장하지 않는다. 실기 E2E는 현재 NOT_RUN.
- `docs/` — 타당성·실측·출시·인수인계 기록. `PROJECT_AUDIT.md` — 최신 기능 감사 + 조치 상태(§10).
  카카오톡 업데이트 대응은 `docs/PROFILE_UPDATE.md` 플레이북을 따른다.
- `docs/UX_AUDIT_2026-12-21.md` — 트레이·알림·메뉴 UX 점검과 조치(UX-001~019).
  사용자 문구는 `tray/status.rs`의 상태 요약·notice를 거치고 내부 용어를 쓰지 않는다.
  메뉴 항목은 `tray/menu_model.rs`(단축키 중복 금지 테스트), 헬퍼 실패문은
  `reflow::friendly_failure`를 거친다. 코드 서명은 `scripts/sign_binaries.ps1`.
- `profiles/beta-26.9.2.447.json` — 검증된 프로파일. `schema.json` — 프로파일 스키마.

## 작업 시 주의

- 로그·덤프·이슈 본문에 창 제목·채팅 내용·토큰 등 PII를 남기지 않는다
  (`runtime/redact.rs`, CI privacy scan).
- 테스트는 FIRST 원칙: 픽스처 경로를 `crates/*/tests/`에 두고,
  테스트 경로와 뮤텍스 이름을 제품 상태에서 격리한다.
- 변경 전후로 `cargo test --workspace` + `fmt --check` + `clippy -D warnings`를 직접 실행하고
  결과를 확인한다. 실행하지 않은 테스트를 실행했다고 쓰지 않는다.
