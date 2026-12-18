# 감사 후속 조치 및 검증

기준: 2026-11-03, PROJECT_AUDIT.md의 4개 이슈와 Phase 1~3. 제품 코드는 main에서 수정했다. 감사 본문은 조치 전 근거로 유지한다.

## 수정 내용

| 영역 | 구현 결과 | 회귀 검증 |
| --- | --- | --- |
| 원격 로드 수명 | finish_remote_load는 완료한 스레드의 인자만 해제. timeout/대기 실패는 대상 종료까지 버퍼 보존 | remote_load_selftest: 실제 Windows thread를 이벤트로 지연, timeout 뒤 MEM_COMMIT과 읽기 성공, 완료 시 MEM_FREE 확인 |
| 검증 실패 | plan_round_with에서 검증기 주입, 상태 전이 후 do_apply 계산. 레거시 직전도 중단/의도/타깃 확인 | 검증 실패 동일 라운드 no-apply 및 빈 저널, 대상 부재 no-apply |
| HWND 재사용 | SetPropW/GetPropW의 창 인스턴스 표식과 class/owner 재확인. 표식 없는 기록은 NotOwned | 다른/같은 클래스의 같은 PID/start/HWND 재사용, 구버전 기록 거부, 실제 보이지 않는 fixture 창의 생성/파괴 표식 수명 |
| 타깃 대기 | pid=0을 세션 상태로 통합, 1초 이내 주기 탐색, 공통 tray/menu/update/stop 처리 | 시각/설치 주입 retry, 대기 중 의도 변경, no-apply |
| 메뉴 입력 | 수신 순서와 중복 명령을 보존하고 최종 적용만 묶음 처리. 클릭은 정기 관찰 주기를 기다리지 않음 | 두 번 토글, 적용→복원/복원→적용의 최종 의도 |
| 설정 | 별도 settings mutex와 프로세스 내 lock으로 read-modify-write. create_new 임시본, sync_all, rename, 실패 시 임시본 제거 | 스레드/두 자식 프로세스의 독립 필드 갱신, rename 실패 정리, 불가 경로 오류 전달 |
| 저장 오류 | 설정 실패는 트레이 상태·알림/로그. 저널 실패는 알림·종료 코드, 레거시 적용 후 저장 실패 시 복원 시도·추가 적용 중단 | 설정 실패 상태 노출, 기존 apply/restore 및 저널 회귀 |
| update readiness | main 맨 앞 신호 제거, 세션 초기화 뒤 event loop 직전 신호. 타깃 부재/미검증은 정상 대기/관찰 상태로 허용 | 잘못된 프로파일로 실제 앱 초기화가 실패하면 ready 파일이 생성되지 않음. 기존 helper readiness/rollback 통합 테스트 |
| native 부분 성공 | payload는 변경 직전 Loader 소유권을 결과 블록에 기록. readback/사후 측정 실패 시 가능한 경우 restore tail 사용 | payload_selftest: 실제 dispatcher/validator + 합성 Qt API, 적용·복원 왕복/변경 후 오류/Loader 교체/비소유 은닉 거부 |
| 복원 확인 | 소유권 없는 이미 숨겨진 Loader는 인수하지 않음. 복원 후 inspect/포인터/visibility 확인 실패는 RESTORE_FAILED. 실패·재식별 잔재도 다음 시작에서 경고. 2026-12-18: 같은 세대의 `RESTORE_FAILED`·`REIDENTIFY_REQUIRED`는 적용 전 게이트로 재시도 (ISSUE-032) | payload fixture와 비정상 종료 상태 테스트. 실제 QML 레이아웃 검증은 별도 |
| CI/개발 검사 | native 빌드에 새 Windows fixtures 포함, Rust에 번들 해시 정합 검사, CI release build 추가. dev_check는 단계 실패 즉시 중단 | native 빌드, embedded_runtime_matches_the_current_build_artifact, PowerShell parser, 실제 release build |
| 문서 | 리플로우/레거시 안전 정책 구분, 무조건적 복원 보장 제거, stable은 이동 채널임을 명시, 구버전 저널 복구 안내 | README, QT6_QUALITY_GATES, ARCHITECTURE_AND_HANDOFF_PLAN, RELEASE 갱신 |

## 실행 결과

다음은 이 변경에서 실제 실행해 통과한 항목이다. 신규 dependency 설치는 하지 않았다.

- `scripts/build_native_reflow.ps1`: payload DLL·injector 빌드, walk/session_lock/remote_load/payload/marshal selftest, protocol/fence, 독립 SHA-256 대조 통과. 실제 카카오톡에 주입하지 않음.
- `cargo test --workspace --offline --locked`: 전체 통과. 이후 readiness 음성 사례를 추가한 `cargo test -p qt6-app --test profile_cli --offline --locked`도 6/6 통과.
- `cargo test -p qt6-app --example sign_update --offline --locked`: 4/4 통과.
- `cargo clippy --workspace --all-targets --offline --locked -- -D warnings`: 통과.
- `cargo build --release --offline --locked -p qt6-app -p qt6-updater`: 통과. target/release의 두 EXE 생성. ZIP 재게시·업데이트 설치는 하지 않음.
- `cargo fmt --all`, PowerShell 스크립트 전체 parser 검사 통과.

새 HTTP 테스트는 loopback fixture에서 503→200 실제 재시도, 404 비재시도, 크기 초과/해시 불일치 파일 제거를 검사한다. 초기 fixture의 Windows nonblocking 상속 문제를 수정한 뒤 통과했다. fake/fixture 통과를 실기 PASS로 확대하지 않는다.

기존 작업 트리의 native/reflow/profile_pins.h 바이트를 보존했다. 빌드 중 생성된 헤더는 빌드 후 원래 바이트로 복원했으며 감사 시작 시 해시와 같다. 실제 사용자 APPDATA/카카오톡 설치본/시작프로그램 등록은 테스트로 변경하지 않았다.

## 호환성과 남은 검증

- 구버전 레거시 저널은 읽되 창 인스턴스 표식 없는 항목은 표시하지 않는다. 구버전이 숨긴 광고가 남으면 카카오톡 재시작으로 초기화한다.
- 소유권 없는 숨겨진 QML Loader도 자동으로 표시하거나 인수하지 않는다. 카카오톡 재시작을 안내한다.
- 원격 로드 timeout에서 남긴 할당은 대상 프로세스 종료까지 유지될 수 있다. 소량의 메모리 잔재를 감수해 실행 중 인자 해제를 피한다.
- sync_all+rename은 모든 전원 손실/파일 시스템 조건에서 디렉터리 메타데이터 내구성까지 보증하지 않는다.

| 검증 | 상태 | 실행 조건/기대 |
| --- | --- | --- |
| 실제 카카오톡 ON/OFF·종료 복원·정상 채팅/focus | NOT_RUN | 별도 실기 세션에서 원본 광고 노출부터 확인. 변경 전후 비교 및 정상 UI 확인 |
| 실제 앱 재시작/베타 업데이트·미검증 빌드 | NOT_RUN | 재탐색 및 mutation=0 확인. 현재 자동 검증은 fake/fixture 범위 |
| 실제 Explorer 지연/재시작·WM_ENDSESSION·Ctrl+C·초기화 중 stop | NOT_RUN | OS 이벤트 환경에서 아이콘 회복·제한 시간 내 복원/실패 보고 |
| Windows 10/11별 DPI·다중 모니터·한글 경로 | NOT_RUN | 플랫폼별 기하/경로/정상 UI 검증 |
| 1시간 이상 event storm·객체 교체·메모리/핸들 누수 | NOT_RUN | 프로파일과 계정 데이터를 분리한 실측 |
| 실제 GitHub 다운로드/설치·AV 간섭·접속/body timeout | NOT_RUN | 실제 설치본 대신 격리 배포 fixture/테스트 서버에서 장애 주입. 현재는 loopback 오류와 기존 교체/롤백 테스트 통과 |
| 전체 mutation/fuzzing 및 의존성 취약점 DB 조사 | NOT_RUN | 도구·대상 범위를 정한 별도 실행 필요 |

실행하지 않은 위 환경을 완료로 표시하지 않는다. 원격 GitHub는 계정 정지 사유로 403을 반환했다. 로컬 결과와 원격 CI 결과를 구분한다.
