# 기존 로컬 저장소 감사 및 계보 기록 (PROVENANCE.md)

> **문서 버전:** 1.0 / 2026-10-28 KST  
> **참조 저장소:** 로컬 `kakaotalk-pc-adblock-py` 체크아웃 (공개 원격: `https://github.com/twbeatles/kakaotalk-layout-adblocker`)  
> **검토 기준 커밋:** `87e697f1882118faac5cab3ad166be0e129a0b69` (Rust Workspace v11.1.14)  
> **원칙:** 기존 로컬 저장소는 **읽기 전용으로만 참조**하며, 새 프로젝트는 **완전한 독립 Git 저장소 및 독립 크레이트 구조**로 구축합니다.

---

## 1. 컴포넌트별 감사 및 재사용 방침

| 기존 경로 | 원본 역할 | Qt6 새 프로젝트 이관/재사용 방침 |
|---|---|---|
| `rust/crates/kakao-core/src/graph.rs`, `model.rs` | 창 그래프, HWND/PID/Rect 데이터 모델 | **개념 재사용**: Win32 HWND와 소유(Owner) 관계, WebView2 자식 정보를 포괄하는 `qt6-core` 모델로 신규 작성 |
| `rust/crates/kakao-core/src/signals.rs`, `evaluate.rs` | 강/약 신호 판정, 재확인 tick 메커니즘 | **방식 재사용**: 단일 신호에 의존하지 않는 다중 시그니처 판정 구조 차용. 구형 `EVA_Window` 특수 규칙은 배제 |
| `rust/crates/kakao-win32/src/event_hook.rs` | PID 제한 `SetWinEventHook`, 논블로킹 이벤트 큐, 메시지 펌프 | **핵심 재사용**: PID 스코프 훅 및 crossbeam-channel 기반 디바운스 메커니즘을 새 프로젝트로 선별 이관 |
| `rust/crates/kakao-win32/src/process.rs`, `api.rs` | 프로세스 검색, Win32 API 추상화 및 Fake 구현 | **재사용**: 프로세스 열거, `KakaoTalkUI.exe` 타깃팅, 단위 테스트 더블(Fake) 패턴 차용 |
| `rust/crates/kakao-app/src/engine/apply.rs`, `restore.rs` | 변경 직전 스냅샷 보존, 저널 기반 복원 | **재사용**: `MutationSafetyGate` 및 `RestoreJournal` 상태 기계 구조 계승 |
| `layout_rules_v11.json`, `rules.rs` | 구버전 `EVA_Window`, `OnlineMainView` 리사이즈 규칙 | **완전 폐기**: Qt6에서는 메인뷰 리사이징이 불가능하며 불필요함. 과거 버전 호환 레퍼런스로만 보존 |
| `rust/crates/kakao-updater/*` | 자동 업데이터 | **MVP 배제**: 기본 CLI 코어 안정화 후 별도 단계에서 고려 |

---

## 2. 라이선스 및 지적 재산권 검토

- 기존 저장소의 Rust 크레이트 패키지는 `MIT` 라이선스 정책을 준수하고 있습니다.
- 새 저장소는 기존 프로젝트의 빌드 산출물이나 설정을 혼용하지 않도록 독립적인 패키지명(`kakaotalk-qt6-adblocker`), 독립된 뮤텍스(`Local\KakaoTalkQt6AdBlockerSingleInstance`·`Local\KakaoTalkQt6AdBlocker_Config`), 독립된 로컬 설정 경로를 가집니다.
- 카카오톡 자체의 바이너리 및 리소스는 저장소에 절대 포함되지 않으며, 테스트는 인메모리 합성 픽스처(Synthetic Fixtures)를 기반으로 합니다.

---

## 3. 2026-10-28 추가 이식 기록 (자동업데이트·뼈대)

> **원본 저장소:** 로컬 `kakaotalk-pc-adblock-py` 체크아웃
> (원격: `https://github.com/twbeatles/kakaotalk-pc-adblock-py`)
> **검토 기준 커밋:** `87e697f1882118faac5cab3ad166be0e129a0b69`
> (`ci: add scheduled dependency audits and local security checks`,
> 2026-10-26, 로컬 `git status` clean 확인 후 읽기 전용 참조 —
> 원본에 쓰기·빌드 산출물 오염 없음)
> **라이선스 검토:** 원본 워크스페이스 `rust/Cargo.toml`의
> `[workspace.package] license = "MIT"` 선언 확인. 이식 시점에는 루트 `LICENSE` 파일이
> 없었으나 전 크레이트가 동일 MIT 선언을 계승하므로 호환으로 판단했고,
> 이후 본 저장소 루트 `LICENSE`(MIT)가 추가되어 현재는 루트 라이선스로 직접 확인된다.
> 카카오톡 바이너리·리소스·서드파티 아이콘은 이식하지 않았다.

### 3.1 파일별 이식표

| 새 경로 | 원본 경로 | 원본 역할 | 변경사항 |
|---|---|---|---|
| `crates/qt6-updater/src/lib.rs` (퍼사드) + `error.rs`·`options.rs`·`hash.rs`·`process.rs`·`backup.rs`·`env.rs`·`install.rs`·`readiness.rs` | `rust/crates/kakao-updater/src/lib.rs` | 교체 엔진·환경 살균·handshake | 프로토콜 `qt6-adblocker-updater-protocol-1`, env `QT6ADB_UPDATE_READY_FILE`, `tracing`→표준출력. 2026-11-03 책임별 분할(로직 동일, 공개 경로 유지) |
| `crates/qt6-updater/src/transaction.rs` | `rust/crates/kakao-updater/src/transaction.rs` | 원자적 교체·롤백 | 임시파일 접두사만 독립명, 로직 동일 |
| `crates/qt6-updater/src/main.rs` | `rust/crates/kakao-updater/src/main.rs` | 헬퍼 CLI | 기본 exe명 `kakaotalk-qt6-adblocker.exe`, 토큰·문구 독립화 |
| `crates/qt6-updater/build.rs` | `rust/crates/kakao-updater/build.rs` | asInvoker 매니페스트 | 제품명·파일명 독립명 |
| `crates/qt6-app/build.rs` | `rust/crates/kakao-app/build.rs` | 버전리소스·아이콘 | 아이콘 누락 시 panic 대신 건너뜀, 제품명 독립명 |
| `crates/qt6-app/src/update/error.rs` | `rust/crates/kakao-app/src/updater/error.rs` | 오류 타입 | 변경 없음 |
| `crates/qt6-app/src/update/model.rs` | `rust/crates/kakao-app/src/updater/model.rs` | 채널 상수·타입 | 매니페스트·다운로드 URL·아티팩트명·헬퍼명 독립 채널, 레거시 접두사 제거 |
| `crates/qt6-app/src/update/version.rs` | `rust/crates/kakao-app/src/updater/version.rs` | 버전 비교 | 변경 없음 |
| `crates/qt6-app/src/update/canonical.rs` | `rust/crates/kakao-app/src/updater/canonical.rs` | Python 호환 canonical JSON | 변경 없음 |
| `crates/qt6-app/src/update/manifest.rs` | `rust/crates/kakao-app/src/updater/manifest.rs` | 서명 매니페스트 검증 | 독립 채널 URL 고정, 미발급 키 fail-closed, 키 주입형 검증 함수 분리 |
| `crates/qt6-app/src/update/http.rs` | `rust/crates/kakao-app/src/updater/http.rs` | 다운로드·재시도 | 상수만 독립값, 로직 동일 |
| `crates/qt6-app/src/update/staging.rs` (퍼사드) + `staging/lock.rs`·`sweep.rs`·`helper.rs`·`launch.rs` | `rust/crates/kakao-app/src/updater/staging.rs` | 스테이징·헬퍼 실행 | 헬퍼명·접두사 독립명, **재실행 인자 전달 없음**(`--apply` 자동 계승 금지). 2026-11-03 책임별 분할(로직 동일, 공개 경로 유지) |
| `crates/qt6-app/src/config.rs` | `rust/crates/kakao-app/src/config/paths.rs` | 버전·경로·공개키 | 버전=Cargo 패키지, 설정 dir `KakaoTalkQt6AdBlocker`, 공개키 미발급(빈 값) |
| `crates/qt6-win32/src/process.rs` | `rust/crates/kakao-win32/src/process.rs` | PID 열거·생존·핸들 감시 | 대상 `KakaoTalkUI.exe`, 생성시각·이미지경로 조회 추가 |
| `crates/qt6-win32/src/single_instance.rs` | `rust/crates/kakao-win32/src/single_instance.rs` | 단일·설정 뮤텍스 | 뮤텍스명 독립화 (`KakaoTalkQt6AdBlockerSingleInstance` 등) |
| `crates/qt6-app/src/main.rs` (`--check-update`/`--update`) | `rust/crates/kakao-app/src/updater/staging.rs` (`apply_update`) + `args.rs` | 업데이트 실행 흐름 | single-flight·헬퍼 인계 후 즉시 종료 흐름 계승 |

### 3.3 후속 갭 클로저 (2026-10-28, 3자 감사 기반 12항목)

내부 감사(참조 저장소·문서·구현 3자 대조) 지적 12항목을 아래와 같이 해소했다.
검증: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`
(58+ 테스트), 실측 `--shadow`/`--dump-tree` (PID 5708, 변경 0건).

| # | 지적 | 해소 |
|---|---|---|
| 1 | `--off`/`--restore-and-exit`이 빈 복원 보고 | 영속 저널(`%APPDATA%/KakaoTalkQt6AdBlocker/restore_journal.json`, 원자 저장·손상 자가치유) 도입, R05 종료 코드 5 적용 |
| 2 | respawn 차단기 미발동 | 이전 실행분 재등장 감지 + 60초/5회 차단기 + 저널 영속, `MAX_RESPAWN_HITS=64` 상한·정렬 (항목 12 포함 해소) |
| 3 | 경쟁 뮤테이터 미검출 | 전임 exe 탐지(`find_conflicting_mutators`) + `ConfigMutex` 획득 실패 시 중단, 게이트 `ConflictNoTouch` |
| 5 | WinEventHook 안전성 | 세대 가드(덮어쓰기·오판 Drop 방지), 드롭 카운터, COM MTA 펌프 스레드 + `spawn_hook_thread` |
| 6 | shadow 하드코딩·프로파일 미연동 | 실측 incomplete 전달, `evaluate_with_profile` (패턴·마스크·범위·소유자 규칙), `profile_override` 감사 기록 |
| 4 | 상주 루프 부재 | `--watch`/`--watch --apply`: 이벤트+주기 재평가, 30초 드리프트 중단(I10), Ctrl+C 복원 종료 |
| 7 | 업데이터 단일 공중·RAM 버퍼·정리 | 프로세스 간 락(헬퍼 `--lock-file` 인계·해제), 64KB 스트리밍+상한 해시, 24시간 스테이징 청소 |
| 8 | 플랫폼 표면 부재 | 원자 설정 저장소+자가치유, 1MB×3 로그 회전, HKCU Run 등록/해제/확인 (등록은 `--watch` 섀도우만) |
| 10 | CLI 플래그 미동작 | `--shadow` 강제, `--no-redact`, update 계열의 프로파일 선행 로드 제거, rounds/interval 용도 명시 |
| 11 | 그래프·토큰표 부재 | `WindowGraph` (자식 링크 상한 64, 순환 방지), `AD_TOKENS` 표, 엔진 CandidateState·감사 로그(256 상한) |
| 9 | 오라클 4케이스·CI 부재 | 12케이스(경계 B01/B02, 약한 신호 E01/A01, 로그인 N05, 토스트 N06, 타프로세스 N08) + `.github/workflows/ci.yml`(fmt/clippy/test/privacy) + `scripts/` |
| 12 | respawn Vec 무제한 | 항목 2에서 해소 (정렬+64 상한) |

### 3.4 남은 한계 (정직한 기록)

- 트레이 UI·풍선 알림: 참조 저장소의 `tray` 모듈은 이식하지 않았다
  (CLI 우선, 필요 시 후속 단계).
- CEF/레거시 토큰 전체표: `AD_TOKENS`는 현재 단일 토큰. 추가 토큰은
  실측 증거 확보 후 확장한다.
- 미지의 경쟁 뮤테이터(문서화되지 않은 제3자 차단기)는 탐지 불가.
- 자동 `--apply` (시작프로그램·업데이트 후 자동 은닉)는 의도적으로 미지원:
  은닉은 항상 명시적 실행에서만.

### 3.4 릴리스 키 세리머니 및 v0.1.0 게시 (2026-10-28)

- ed25519 서명키를 새로 생성했다. 비밀키는 리포지토리 밖에 보관한다
  (`%USERPROFILE%\.qt6adb\update_signing.key`, 백업 필수).
  공개키(base64)는 `crates/qt6-app/src/config.rs`의
  `UPDATE_PUBLIC_KEY_B64`에 임베드되어 초기 커밋에 포함됐다.
- `cargo build --release` 산출물 2종 + 서명 `update.json`을
  GitHub 릴리스 `v0.1.0`에 게시했다
  (에셋: `kakaotalk-qt6-adblocker.exe`, `qt6-updater.exe`, `update.json`).
- 서명 검증 실측: 릴리스 바이너리 `--check-update` →
  "already on the latest version (0.1.0)" (서명 유효 + 버전 동일).
  위조 서명 거부는 단위 테스트(`verifies_signed_manifest_and_rejects_forgery`)로 커버.
- 이후 릴리스 절차: 버전 상향 → 릴리스 빌드 → `update.json` 페이로드 작성
  (canonical JSON) → 비밀키로 서명 → `gh release create vX.Y.Z`에 3종 에셋 첨부.

### 3.5 의도적 비이식 항목 (초기 계획 유지)

- `kakao-app/src/engine/*` (구형 EVA/`OnlineMainView` 리사이즈 엔진):
  Qt6에서는 메인뷰 리사이징이 불가능하므로 이식하지 않음
  (FEASIBILITY §1.3 `UNSUPPORTED`).
- `layout_rules_v11.json`의 `EVA_Window` 규칙: 회귀 레퍼런스로만 유지.
- `kakao-win32/src/tray/*` (트레이 UI): MVP 범위 밖, 추후 단계.
- 원본 업데이트 공개키·매니페스트 URL·서명: 독립 채널 원칙에 따라
  이식하지 않고 빈 키 fail-closed 로 대체 (릴리스 절차는 `README.md` 참조).
- PyInstaller 잔재(`_MEIPASS` 등) 살균 로직은 유지: 헬퍼가 동결(frozen)
  자식으로 오인되는 것을 막는 방어이므로 그대로 둠.

### 3.6 v0.1.1 릴리스 — 감사 지적 7건 수정 (2026-10-28)

- `PROJECT_AUDIT.md` 감사에서 확정된 7건(`[ISSUE-001]`~`[ISSUE-007]`)을 모두
  수정하고 회귀 테스트를 추가했다 (테스트 61 → 73종, 전수 통과).
- `[ISSUE-001]` 치명: 앱 진입점에서 헬퍼 준비 handshake(`QT6ADB_UPDATE_READY_FILE`)
  응답 — v0.1.1부터 `--update`가 실제 정착한다. v0.1.0 설치본은 준비 신호가
  없어 자동 업데이트 불가 → 한 번 수동 교체 필요 (README 한계 항목 고지).
- `[ISSUE-003]` 서명 검증을 실제화: `WinVerifyTrust` 기반
  `embedded_signature_is_valid` + SHA-256 핀 조합. 지문 자기비교 폐기,
  `--inspect`가 서명·해시 상태를 실제 출력.
- `[ISSUE-007]` 매니페스트 `expires_at` 엄격 UTC 파싱 + 파싱 불가 시 거부.
  v0.1.1 `update.json`부터 `expires_at`을 포함한다.
- `[ISSUE-002]` 복원 경로 단일 인스턴스 직렬화 + 저널·설정 tmp 고유명.
- `[ISSUE-004]` 죽은 소유자 저널 항목 자동 정리, `[ISSUE-005]` 타깃 재시작 시
  후크 재설치, `[ISSUE-006]` 드리프트 중단 연속-성공 해제.
- 릴리스 절차는 §3.4와 동일: 버전 상향 → 릴리스 빌드 → 페이로드 작성 →
  비밀키 서명 → 3종 에셋 게시. 커밋된 `update.json` 무결성은 단위 테스트
  (`committed_update_json_verifies_against_embedded_key`)로 고정.

### 3.7 v0.1.4 릴리스 — v0.1.3 감사 지적 수정 (2026-10-28)

- `PROJECT_AUDIT.md`의 `[ISSUE-001]`~`[ISSUE-006]`과 갭·문서 불일치를 모두
  수정했다 (테스트 106 → 114종, 전수 통과). 상세는 같은 문서 §0.
- 상주 안정성: 카카오톡이 없으면 종료하지 않고 대기(`[ISSUE-001]`), 정리 실패를
  사용자 의도와 분리하고 백오프로 재시도(`[ISSUE-002]`, `[ISSUE-004]`),
  `--update`가 실행 중인 상주를 복원·종료한 뒤 교체(`[ISSUE-005]`),
  저널은 미복원 항목만 저장(`[ISSUE-006]`).
- 네이티브 실행기: GUI 마샬 타임아웃 시 수명 경합(use-after-free)을 제거했다
  (`[ISSUE-003]`). `native/reflow/marshal_selftest.c`가 `build_native_reflow.ps1`에서
  실행되며, 수정 전 코드에서는 접근 위반으로 실패함을 확인했다.
- 트레이 창을 숨김 최상위 창으로 바꿔 `WM_ENDSESSION`(로그오프 복원)과
  `TaskbarCreated`(탐색기 재시작 후 아이콘 재등록)를 실제로 받는다.
- 릴리스 절차는 §3.4와 동일. 서명 비밀키는 리포지토리 밖에만 있다.
### 3.8 v0.1.5 릴리스 — 감사 후속·이식성 정비 (2026-10-29)

- Rust 에디션 `2024` 전환 + `rust-toolchain.toml` 고정. `cargo update`는 이미
  최신 호환이라 lock 변경은 `getrandom` 직접 의존 1건뿐. 새 Clippy 린트
  (let-chain·`unsafe` env)를 코드에 반영하고 회귀 테스트를 추가했다.
- 타 PC 릴리스 갱신: `docs/RELEASE.md` 절차서, `scripts/new_release.ps1`
  (드라이런 기본·`-Publish` 게시), `crates/qt6-app/examples/sign_update.rs`
  (키 발급·공개키 확인·EXE 서명), `rust-toolchain.toml`을 추가했다.
- 문서 위생: 계정명·로컬 절대 경로·세션 한정 값을 추적 파일에서 제거하고,
  CI privacy 게이트에 로컬 경로 패턴 검사를 추가했다.
- 서명키는 교체하지 않았다. 기존 설치본의 `--check-update`·`--update`는
  그대로 동작한다.
- 릴리스 절차는 `docs/RELEASE.md`를 따른다: 버전 상향 → 릴리스 빌드 →
  `update.json` 서명·검증 → `git tag v0.1.5` → 4종 에셋 게시. 원격의 v0.1.4(§3.7, 미릴리스)와 번호가 겹쳐 v0.1.5로 게시한다.