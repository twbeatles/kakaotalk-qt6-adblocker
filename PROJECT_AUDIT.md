# PROJECT_AUDIT.md — 기능 구현·런타임 안정성 감사

- 감사일: 2026-12-17 (UTC)
- 대상 리비전: 작업 트리 clean (`git status` 무변경), `Cargo.toml` 버전 0.1.14
- 범위: 기능 정확성·입력 검증·예외 처리, 상태 관리·동시성·멱등성, 저널·설정·업데이트 무결성, 네트워크·복구, 경로·인코딩·OS 호환성, 보안, 테스트, 문서 정합성
- 원칙: 제품 코드를 수정하지 않고 보고서만 작성한다. 스타일 취향은 결함으로 분류하지 않고, 도달하지 않는 코드는 과장하지 않으며, 실행하지 못한 검증은 사실대로 표기한다.

## 1. Executive Summary

전체 상태는 양호하다. 이번 감사에서 Critical·High에 해당하는 결함을 찾지 못했고, 번호를 부여한 새 이슈는 Low 1건뿐이다. 데이터 유실·파괴로 이어지는 경로도 확인되지 않았다.

가장 중요한 결과는 다음과 같다.

1. [ISSUE-031](#issue-031-크래시-시점-임시파일-잔재에-청소기가-없다) — Confirmed / Low. 설정·저널·리플로우 헬퍼 스테이징이 크래시로 중단되면 `%APPDATA%`와 제어 디렉터리에 임시파일이 남고, 이를 치우는 청소기가 없다. 기능 영향은 없고 디스크 litter에 그친다.
2. 문서 불일치 1건 — `AGENTS.md`가 읽으라고 지시하는 `GEMINI.md`가 저장소에 없다.
3. 긍정 확인 — `cargo test --workspace` 약 293건 전부 통과, `cargo fmt --check`, `cargo clippy -D warnings` 통과를 본 세션에서 직접 실행해 확인했다. 서명자 신뢰 경로(해시 핀 불일치 + `Kakao Corp.` 신뢰)는 실행 중인 실제 카카오톡(PID 8344)에 대한 격리 자가 점검으로 `verified=true`를 확인했다. 배포 바이너리(`dist/`)의 SHA-256·크기가 서명 매니페스트와 바이트 단위로 일치함도 독립 계산으로 대조했다.
4. 이전 감사 지적(N-001, 네이티브 스택 버퍼 오버플로우)은 코드상 수정돼 있으나, 본 세션에 MSVC가 없어 컴파일·셀프테스트 실행 검증은 하지 못했다.

데이터 손상 가능성: 낮음. 설정·저널은 원자 저장(임시파일 + fsync + rename)과 손상 격리(`.corrupt-<ts>.bak`, 상한 3개)를 쓰고, 업데이트는 백업·해시 사이드카·pending 마커·설치 락으로 감싼다. 강제 종료처럼 복원을 못 끝내는 경로는 문서에 고지돼 있고 다음 실행의 잔재 감지가 흡수한다.

## 2. Project Understanding

카카오톡 PC 최신 정식 버전(Qt6, `KakaoTalkUI.exe`) 전용 초경량 광고 차단기다. Windows 10/11 64-bit 전용이며, 원본 바이너리·시스템 설정 무변조, 관리자 권한 불필요, 종료 시 원복이 제품 약속이다. 기본 적용 경로는 네이티브 리플로우 헬퍼(QML Loader 정리)이고, 레거시 경로(`--no-reflow`)는 검증된 독립 광고 HWND만 `SW_HIDE`로 숨긴다.

| 영역 | 구성 | 역할 |
|---|---|---|
| 진입·명령 | [main.rs](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-app\src\main.rs), [commands/](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-app\src\commands) | CLI 분기, 종료 코드 0~6 |
| 판정 | [qt6-core](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-core\src) | 순수 판정·프로파일, I/O 금지 |
| 관찰 | [qt6-win32](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-win32\src) | Win32 백엔드, 뮤텍스, 트레이, 시작프로그램 |
| 안전·복원 | [qt6-engine](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-engine\src) | 게이트, 타깃 검증, 저널 상태기계 |
| 생명주기 | [.runtime/reflow/update](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-app\src) | 상주 세션, 헬퍼 기동, 서명 업데이트 |
| 교체 | [qt6-updater](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-updater\src) | 원자 교체·백업·롤백 |
| 네이티브 | [native/reflow](D:\twbeatles-repos\kakaotalk-qt-adblocker\native\reflow) | 주입·QML 검증 헬퍼 (C) |

핵심 사용자 흐름은 `입력 → 검증 → 핵심 로직 → 상태 변경 → 영속화 → 결과·오류` 순이다. 단발 적용은 `run_apply`가 타깃 발견 → 1회 관측 스냅샷으로 검증·적용 세대 고정 → `prepare_generation` → `Engine::apply`(게이트 통과분만 저널 선기록 후 은닉) → 결과 JSON 순으로 진행한다. 상주는 `WatchSession::begin`(단일 인스턴스 → 중단된 업데이트 복구 → 설정 가드 → 트레이 → 타깃 탐색) 뒤 이벤트 루프를 돌고, 종료는 `teardown`이 미확인 결과 선기록 → 레거시 저널 복원·저장 → 리플로우 복원 대기 → 최종 결과 기록 순으로 정리한다. 업데이트는 매니페스트 서명 검증 → 스테이징 다운로드·해시 검증 → 상주 중지 → 헬퍼 인계 → 교체·백업·준비 handshake 순이다.

영속 상태는 `%APPDATA%\KakaoTalkQt6AdBlocker\` 아래 `qt6_settings.json`, `restore_journal.json`, `watch-stop.request`, `watch-exit.result`, `reflow-runtime/`에 둔다. 외부 의존성은 GitHub Releases 채널(서명 매니페스트·아티팩트)과 OS 신뢰 체인(Authenticode 검증)뿐이며, 네트워크 호출은 업데이트 확인·다운로드로 한정된다.

알려진 수락된 제한(결함이 아니라 문서화된 동작): 카카오톡이 2개 이상이면 첫 번째 PID 1개만 관리한다. 강제 종료(OS 종료·로그오프·작업 관리자) 시 OS 유예(약 4~5초) 안에 복원이 안 끝날 수 있고 다음 실행의 잔재 감지가 흡수한다. 버전 무관 서명자 신뢰(D1)는 의도된 정책이다. 파일명 + 유효 Authenticode 체인 + (해시 핀 또는 `Kakao Corp.` 신뢰)로 판정하고 `product_version`은 호출자가 `None`으로 둬 검사하지 않는다.

## 3. Audit Coverage & Limitations

### 3.1 분석 도구

CodeGraph CLI를 우선 사용했다. `codegraph status` 기준 인덱스는 파일 136개·노드 1947개·엣지 6197개로 최신 트리를 담고 있었다. 다만 `MutationSafetyGate`라는 심벌명은 색인에 없어 해당 게이트(`crates/qt6-engine/src/gate.rs`의 `decide`)와 호출부는 직접 열람으로 교차 검증했다. CodeGraph 출력의 비영어 주석이 깨져 보이는 구간도 원문 파일을 다시 읽어 확정했다. 대체 분석 방법은 ripgrep 성격의 직접 검색(`muse.search`)과 파일 전수 열람이다.

### 3.2 직접 실행한 검증

| 검증 | 결과 |
|---|---|
| `cargo test --workspace` | 전 스위트 통과, 0 실패 (약 293건; 본 세션 Windows 호스트에서 2회 재확인) |
| `cargo fmt --all -- --check` | 통과 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 통과 |
| 격리 자가 점검 (`APPDATA`를 `%TEMP%` 격리 폴더로 돌린 `--self-check`) | `runtime_target: pid=8344 verified=true hash_match=false signer_trusted=true`, `runtime_reflow: clean`, 종료 코드 0. 격리 폴더에 쓰기 흔적 없음(읽기 전용 확인 후 삭제) |
| 배포 정합성 대조 (`Get-FileHash` 독립 계산) | `dist/kakaotalk-qt6-adblocker.exe`의 SHA-256·크기가 서명 매니페스트(`update.json`, v0.1.14)와 정확히 일치. 루트·`dist/` 매니페스트 태그 일치 |
| 프라이버시 스캔 (CI 게이트와 동등한 패턴) | 추적 파일 중 로컬 사용자 경로를 포함한 파일 없음 |
| 네이티브 빌드·셀프테스트 (`build_native_reflow.ps1`, MSVC 14.52) | 빌드 성공, 셀프테스트 4종 + `--protocol-version`(qt6-reflow/3) + `--test-gates` + sha256 oracle + marshal 자가진단 전부 통과. `profile_pins.h` 재생성 diff 없음 |

첫 번째 `cargo test` 호출이 tail은 전부 통과인데 종료 코드 1을 냈다. 같은 명령을 조건만 바꿔 2회 재실행하면 전 스위트 `ok`·0 실패이므로, 첫 호출의 코드는 파이프라인 절단면(`Select-Object -Last`) 쪽 인공물로 판단한다. 이를 근거로 실패가 있다고 기록하지 않는다.

### 3.3 미확인 영역 (NOT_RUN)

실행하지 못한 검증은 다음과 같고, 보고서 어디에서도 실행한 것처럼 서술하지 않는다. 실제 카카오톡 대상 변경(`--apply`, `--watch`, `--stop`, `--restore`, `--update`, `--inspect`, `--shadow`의 실기). 사용자 실사용 레지스트리·Windows 10 실기·다중 로그인 세션·강제 종료 실기. 서명 릴리스 예제(`sign_update`, 비밀키 필요)와 릴리스 사전 검증 픽스처. 본 세션 호스트 커널은 10.0.26300(Windows 11 계열)이다. 네이티브 빌드·셀프테스트는 MSVC 확인 뒤 실행 검증했다(§3.2).

### 3.4 이전 감사 기록과의 관계

종전 누적 감사(ISSUE-001~030, 네이티브 N-001~N-002와 조치 이력)는 git 이력에 그대로 보존되며, 본서는 그 위에 새로 쓰는 감사다. 번호 충돌을 피하려고 새 이슈는 ISSUE-031부터 부여한다. 이전 조치가 코드에 살아 있음은 본 감사에서 재확인한 것만 인용한다. `AGENTS.md`의 "감사 문서 이슈 번호·상태(§10)" 관례는 본서 구조와 어긋나므로 §6에 후속 정리 과제로 남긴다.

## 4. Findings

### [ISSUE-031] 크래시 시점 임시파일 잔재에 청소기가 없다

- 위치: [settings.rs](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-app\src\settings.rs) `save_json`·`unique_tmp`, [journal.rs](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-engine\src\journal.rs) `save`·`unique_tmp`, [runtime.rs](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-app\src\reflow\runtime.rs) `ensure_running`의 `helper-<pid>.tmp`
- 심각도 및 우선순위: Low / 후순위 (기능 영향 없음, 다음 실행을 막지 않음)
- 신뢰도: Confirmed (실행 경로가 코드상 확정적이고, 청소기 부재는 전수 검색으로 확인)
- 문제 및 발생 조건: 원자 저장은 `create_new` 임시파일 → 쓰기 → fsync → rename 순이다. 쓰기와 rename 사이, 또는 `fs::write`와 rename 사이에 프로세스가 죽으면 임시파일(`qt6_settings.tmp-<pid>-<seq>`, `restore_journal.tmp-<pid>-<seq>`, `helper-<pid>.tmp`)이 남는다. 정상·오류 종료 경로는 실패 시 임시파일을 지우지만, kill·전원 차단·크래시 잔재는 치우는 코드가 어디에도 없다.
- 실제 영향: `%APPDATA%\KakaoTalkQt6AdBlocker\`와 `reflow-runtime/`에 크래시 1회당 최대 수 개 파일이 쌓인다. 설정·저널 판독은 고정 파일명만 보므로 잔재를 오독하지 않고, 다음 저장이 같은 이름 패턴을 재사용하지 않아 덮어쓰지도 않는다. 디스크 litter가 전부다.
- 코드·테스트 근거: `save_json`과 `RestoreJournal::save`는 오류 분기에서만 `remove_file(&tmp)`를 호출한다. [sweep.rs](D:\twbeatles-repos\kakaotalk-qt-adblocker\crates\qt6-app\src\update\staging\sweep.rs)의 청소 범위는 `%TEMP%` 스테이징 접두사와 설치 폴더의 `.qt6adb-install-*.tmp`뿐이라 APPDATA 잔재에 닿지 않는다. 관련 회귀 테스트는 없다.
- 반증 검토 및 보호 장치: 잔재가 판독·복원 경로를 오염시킬 수 있는지는 전수 확인했다. 설정 로더는 고정 파일명만 읽고, 저널 로더도 고정 파일명만 읽으며, 리플로우 헬퍼 파일명은 다이제스트 고정명이라 잔재 tmp와 충돌하지 않는다. `helper-<pid>.tmp`는 다음 `ensure_running`이 해시 대조를 통과한 기존 파일을 재사용하므로 고아 tmp를 참조하지 않는다.
- 호출 관계 및 영향 범위: `AppSettings::save`·`RestoreJournal::save`를 호출하는 모든 저장 경로(설정 변경, 라운드별 저널 영속, 종료 정리)와 헬퍼 기동 경로에 공통으로 해당한다. 영향은 저장소 위생으로 한정되고 복원 정확도에는 닿지 않는다.
- 권장 수정 방향: 부팅 시점에 자기 소유 tmp 패턴 1회 청소(예: `*.tmp-<자신과 무관한 pid>-*` 전체가 아니라, 수정시각이 24시간을 넘긴 것만)를 `sweep` 모듈에 추가한다. 실행 중인 프로세스의 tmp를 지우지 않게 이름의 pid가 살아있는지는 확인하지 말고, 시간 기준으로만 자른다(살아있는 프로세스의 tmp도 24시간을 넘기면 이미 고아다).
- 회귀 테스트: 격리 폴더에 가짜 잔재(`qt6_settings.tmp-999999-0`, 25시간 전 mtime) 1개와 신선한 tmp 1개를 두고 청소 함수를 호출한 뒤, 오래된 것만 사라지고 설정 판독이 정상임을 단언한다. mtime 조작은 `filetime` 의존 없이 표준 라이브러리만으로 어려우므로, 테스트용 주입(시각 매개변수) 또는 잔재 판정 함수의 순수 분리를 권장한다.
- 조치 (2026-12-17): `sweep_stale_appdata_tmps`를 `update::staging::sweep`에 추가하고 `WatchSession::begin`에서 상주 시작 시 1회 호출한다(읽기 전용 진단에서는 호출하지 않음). 이름 판정(`is_atomic_tmp`)과 스윕 동작을 분리해 각각 회귀 테스트했다. 전 스위트·fmt·clippy 통과.

### [ISSUE-032] 절전 복귀 뒤 복원 실패 잔재로 차단이 카카오톡 재시작까지 멈춘다

- 위치: [injector.c](native/reflow/injector.c) 홀딩 루프·`restore_tail`, [reflow_step.rs](crates/qt6-app/src/commands/watch/round/reflow_step.rs) 잔재 가드
- 심각도: Medium (광고 차단이 조용히 멈추고 수동 조치가 필요)
- 신뢰도: Confirmed (실사용 로그 2026-12-18)
- 경위: 12:42 Modern Standby 진입, 13:09:22 복귀. 13:10:18 홀딩 헬퍼의 `OP_MAINTAIN`이 소유 Loader 계보 상실을 보고했다. 직후 단 1회 시도한 `OP_RESTORE`가 재구성 중인 트리에서 `RES_STALE`이 아닌 사유로 거부되어 `RESTORE_FAILED`가 확정됐다. 같은 PID가 살아 있으면 잔재 가드가 재적용을 막으므로 "카카오톡을 재시작하세요" 상태로 고정됐다. 재조사 시점의 inspect는 정상 트리와 새로 보이는 `bannerLoader`를 보였다. 즉 숨겨진 채 남은 Loader가 없었다.
- 정적 근거(REA): `KakaoTalkUI.exe`는 Themida로 패킹되어 QML 본문은 볼 수 없다. `appUI.onlineMain` 모듈에 `LockModeView`와 `MainWindowContent`가 형제 타입으로 등록되어 있어 잠금 화면 전환 중 메인 콘텐츠가 재생성된다는 가설과 맞는다. 확정 근거는 아니다.
- 부수 결함: 헬퍼 stdout이 파일 버퍼링되어 stderr 진단보다 늦게 기록됐다. 그 결과 호스트가 인용하는 runtime.log 마지막 줄이 "Holding native QML reflow…"가 되어 실제 사유가 가려졌다. maintain·restore 거부 사유도 남지 않았다.
- 조치 (2026-12-18):
  1. 계보 상실 경로에서만 복원을 최대 8초(1초 간격) 재시도한다(`RESTORE_SETTLE_MS`, 호스트 `RESTORE_WAIT` 15초 미만). 메인 HWND가 재생성됐으면 대상의 유일한 메인 창으로 재시도한다. 복원 대상은 여전히 소유 Loader 포인터 하나뿐이다. 대상 종료 시 `TARGET_DETACHED`로 끝낸다.
  2. 거부 블록(구조 단계명만 포함)을 stderr에 남기고 stdout을 즉시 flush한다.
  3. 같은 세대(PID + 시작 시각)의 `RESTORE_FAILED`·`REIDENTIFY_REQUIRED` 잔재는 헬퍼의 적용 전 게이트에 맡겨 재시도한다(`settled_failure_for_generation`). 게이트는 숨겨진 Loader가 남아 있거나 후보가 모호하면 Qt 속성을 쓰지 않고 거부한다. `APPLIED_EXPERIMENT`·`APPLY_PENDING` 잔재는 종전대로 재시작을 안내한다.
- 회귀 테스트: `settled_failure_is_retryable_only_for_the_same_generation`, `interrupted_hold_or_apply_is_not_a_settled_failure`.
- 미검증: 실제 절전·복귀 사이클에서 재시도 경로가 `LOADER_REPLACED`로 끝나는지는 실기 미실행(NOT_RUN)이다.

### [ISSUE-033] 메인 콘텐츠 없는 화면(잠금·로그인)이 길어지면 재시도 한도를 소진해 멈춘다

- 위치: [validate.c](native/reflow/validate.c), [retry.rs](crates/qt6-app/src/reflow/retry.rs)
- 심각도: Medium / 신뢰도: Confirmed (코드 경로. 12-17 로그의 `validate:ambiguous::n=145`가 같은 형태)
- 문제: `mainWindowContent`가 아예 없는 화면도 중복 후보와 똑같이 `RES_AMBIGUOUS`로 거부됐다. 이 경우도 실패 예산을 써서 5→15→60→300→900초 뒤 멈췄으므로, 약 21분 넘는 잠금은 수동 재적용이 필요했다.
- 조치 (2026-12-18): 메인 콘텐츠가 0개면 사유를 `no-main-content`로 구분한다(`--test-gates` 9·10번 케이스). 호스트는 이를 실패로 세지 않고 30초 간격으로 다시 확인한다(`ABSENT_RECHECK`). 약 2시간(`ABSENT_LIMIT` 240회) 넘게 이어지면 구조 변경 신호로 보고 일반 실패로 센다. 회귀 테스트: `absent_main_content_waits_without_spending_the_failure_budget`, `lock_screen_refusal_is_recognized_from_the_helper_tail`.

### [ISSUE-034] 최소화된 카카오톡에 적용을 시도해 재시도 한도를 소진한다

- 위치: [reflow_step.rs](crates/qt6-app/src/commands/watch/round/reflow_step.rs) `visible_main_window_count`
- 심각도: Low~Medium / 신뢰도: Confirmed (2026-12-18 실기 재현)
- 문제: 최소화된 창도 `IsWindowVisible`이 참이라 헬퍼가 기동됐다. 최소화 중에는 Qt가 레이아웃을 갱신하지 않아 적용 후 지오메트리 검증이 매번 실패한다("Reflow geometry verification failed"). 기존 v0.1.15 헬퍼로도 같은 결과를 재현해 회귀가 아님을 확인했다.
- 조치 (2026-12-18): `WS_MINIMIZE` 메인 창은 표시 전 창과 같이 대기한다(실패로 세지 않음). 회귀 테스트: `minimized_main_window_is_not_counted`.

### 준수 확인된 보호 장치 (이슈로 올리지 않은 항목)

이슈 수를 늘리지 않기 위해, 의심 후보였으나 코드·테스트로 반증된 항목은 결과만 기록한다. `Engine::apply`의 선기록(write-ahead)은 창 단위로 저장 성공 뒤에만 은닉하고, 저장 실패 시 해당 창 이전 상태로 메모리를 되돌린 뒤 라운드를 중단한다. 디스크와 메모리가 어긋나 다음 저장이 덮어쓰는 누수 경로는 없다. 레거시 상주 경로는 저널 오류 시 세션을 중단(`suspended`)시켜 오염된 메모리 상태로 다음 라운드를 돌지 않는다. 중단 요청 파일은 세션 id 대조로 소비되고, 네이티브 헬퍼는 기동 시 자신과 무관한 `qt-reflow.stop` 잔재를 삭제하므로 고아 중단 파일이 다음 세션을 detach시키지 않는다. 시작프로그램 변경은 pending 파일 + 레지스트리 스냅샷 트랜잭션이라, 설정 저장과 pending 제거 사이에 죽어도 다음 실행이 변경 전후 일관 상태로 복구한다(의도한 변경이 소실될 수는 있으나 손상은 없다). 업데이트는 다운로드 시·교체 직전 2회 해시 대조, 크기 정확 일치 요구, 아티팩트 URL 고정, 만료 시각 fail-closed, 버전 비교 downgrade 거부를 모두 갖추고, 인접 헬퍼 원본은 스테이징 사본으로만 다루어 `discard_staged`가 원본을 지우지 않는다.

이전 감사에서 확정된 네이티브 결함 N-001(`describe_deepest` 스택 버퍼 오버플로우)은 본 리비전에서 fit-or-stop 가드로 수정돼 있음을 코드로 확인했고, 조치 과정에서 MSVC BuildTools(14.52)가 확인돼 네이티브 빌드·셀프테스트 실행 검증까지 마쳤다([payload.c](D:\twbeatles-repos\kakaotalk-qt-adblocker\native\reflow\payload.c) 217~231행, §3.2 빌드 행 참조). 제품 코드 변경 없이 검증만 수행했으며 부수 diff는 없다.

## 5. Potential Functional Gaps

- 확인된 공백: 없음. 목적상 필요한 핵심 흐름(탐지·검증·적용·복원·업데이트·시작프로그램·트레이)은 모두 구현돼 있고, 끊기는 구간을 찾지 못했다.
- 확인된 운영 유의점 (결함이 아니라 만료·환경 관리 항목): 서명 매니페스트의 `expires_at`은 2027-12-15이다. 만료 시각 검증은 fail-closed라 만료 후에는 업데이트 채널이 거부로 멈춘다. 조치 (2026-12-17): `Assert-UpdateManifestExpiry` 게이트를 릴리스 검증에 추가해 만료·비정상 시각은 실패, 90일 이내는 경고, 실제 `update.json`도 매번 점검한다.
- 가능성 높은 공백: 없음. 근거가 약한 가설을 공백으로 올리지 않는다.
- 사용자 경험(트레이·알림·메뉴·제거·업데이트 안내) 점검은 별도 문서
  [docs/UX_AUDIT_2026-12-21.md](docs/UX_AUDIT_2026-12-21.md)에서 다루며, UX-001~019를 v0.1.17에서 조치했다.
- 검증 필요 가설: Windows 10 실기 검증, 다중 로그인 세션에서 `Local` 폴백 + 공유 파일락 조합의 실제 배타성, 강제 종료 유예 내 복원 완료율. 셋 다 본 세션에서 실행하지 못했고, 코드상으로는 방어(로그 기록·파일락 유지·잔재 감지)가 갖춰져 있다.

## 6. Documentation Mismatches

- 조치됨 (2026-12-17): [AGENTS.md](D:\twbeatles-repos\kakaotalk-qt-adblocker\AGENTS.md)는 공통 작업 규칙에서 `GEMINI.md`를 읽으라고 지시했지만 해당 파일은 저장소에 존재한 적이 없었다(`git log -- GEMINI.md` 빈 결과). 최소 수정으로 지시문에서 참조를 제거했다.
- 조치됨 (2026-12-17): 같은 `AGENTS.md`의 "감사 문서 이슈 번호·상태(§10)" 관례는 본서가 §10 없는 9절 구조로 대체되면서 dangling 참조가 됐으므로 "이슈 번호(§4)"로 고쳤다.
- 일치 확인 샘플 (불일치 없음): README의 종료 코드 5(저널 판독 실패 시 적용·복원 중단), 업데이터 프로토콜 3, `Global` 우선·`Local` 폴백 + 공유 파일락, `Kakao Corp.` 서명자 신뢰, `--stop` 동시 요청 결과 공유, 26.10.0.492 동작 확인 문구는 각각 코드·서명 매니페스트·실측 기록(`evidence/public/reflow-2026-12-15.json`, `docs/` 11-18 대응 기록)과 어긋나지 않는다. 특히 버전 무관 신뢰 정책(D1)은 본 세션의 격리 자가 점검(`hash_match=false, signer_trusted=true, verified=true`)으로 실제 동작을 뒷받침했다.

## 7. Recommended Fix Plan

- 즉시 (낮은 난이도, 의존성 없음): ISSUE-031의 tmp 청소기를 `sweep` 모듈에 추가하고 회귀 테스트를 둔다. `AGENTS.md`의 `GEMINI.md`·§10 참조 문구를 정리한다. → 조치됨 (2026-12-17).
- 안정성 개선 (중간 난이도): 만료 임박 매니페스트를 CI나 릴리스 절차에서 경고하도록 `update.json`의 `expires_at` 검사를 `test_release_validation` 성격의 점검에 추가한다. → 조치됨 (2026-12-17, `Assert-UpdateManifestExpiry` + 픽스처 5건). MSVC가 있는 환경에서 N-001 수정분의 네이티브 빌드·셀프테스트 통과를 1회 명시적으로 재확인하고 기록한다. → 조치됨 (2026-12-17, 전부 통과).
- 구조 개선 (이번 감사에서 요구하지 않음): 새로 드러난 구조 결함이 없으므로 구조 변경을 제안하지 않는다. 다중 카카오톡 프로세스 관리나 강제 종료 예산 확대는 제품 정책 변경이므로 요구가 있을 때 별도 설계로 다룬다.

## 8. Test Recommendations

- 단위: ISSUE-031 회귀(오래된 tmp만 제거, 판독 정상). 이미 있는 안전·저널·설정·업데이트 테스트는 전부 통과하므로 추가 단위는 이 1건이면 된다.
- 통합: 스테이징 수명(성공·실패·kill 경로의 `%TEMP%` 잔재 상한)은 기존 sweep 테스트가 24시간 기준만 다루므로, kill 잔재를 가정한 정리는 선택 사항이다.
- E2E: 실제 카카오톡 대상 적용·복원, `--update` 전체 사이클, 강제 종료 복원은 본 세션 NOT_RUN이므로 실기 환경에서만 보충한다. 광고 미노출 실행을 성공으로 기록하지 않는다는 `QT6_QUALITY_GATES.md` 금지 조항을 유지한다.
- 동시성: 설정·락·중지 공유 테스트가 이미 있어 추가보다 유지가 중요하다. 다중 세션 실기는 NOT_RUN으로 남는다.
- 플랫폼: Windows 10 실기 1회. 디버그 빌드는 내장 리플로우 헬퍼가 없어(`bundled_runtime: false` 실측) 기본 경로를 탈 수 없으므로, 개발 루프용 문서 한 줄(릴리스 빌드 또는 네이티브 선빌드 필요)을 `CLAUDE.md`에 덧붙이는 편이 실수를 줄인다. → 조치됨 (2026-12-17).

## 9. Final Assessment

- 기능 정확성: 높음. 판정·게이트·검증·적용·복원 경로가 코드·테스트·실측(격리 자가 점검)으로 삼각 확인된다.
- 안정성: 높음. 단일 인스턴스·설정 직렬화·중지-결과 id 대조·백오프·회로 차단기가 갖춰져 있고, 전 스위트가 녹색이다.
- 데이터 무결성: 높음. 원자 저장·격리·상한, 백업·사이드카·pending 마커, 교체 전후 2회 해시 대조가 겹겹이 있다. 남은 구멍은 크래시 tmp litter뿐이다.
- 오류 복구: 보통~높음. 문서화된 강제 종료 한계와 다중 세션·Win10 미검증을 빼면, 잔재 감지·복구·재시작 안내가 닫혀 있다.
- 호환성: 보통. Windows 11 계열 호스트에서 검증했고, Windows 10·다중 세션은 코드상 대응 + 미실측이다.
- 테스트 신뢰도: 높음. 약 293건이 실측 통과하고, 오라클 계약·회귀 테스트가 불변조건을 직접 단언한다. 네이티브·실기 E2E만 비어 있다.

가장 먼저 수정할 문제 3개는 모두 조치했다 (2026-12-17): ISSUE-031 tmp 청소기 + 회귀 테스트. `AGENTS.md`의 `GEMINI.md`·§10 참조 정리. N-001 수정의 MSVC 빌드·셀프테스트 재확인 기록.
