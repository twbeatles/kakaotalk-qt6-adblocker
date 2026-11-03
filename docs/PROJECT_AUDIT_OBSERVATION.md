# Project Audit — Profiles & Observation Boundaries

- 감사: 2026-11-03 (Asia/Seoul), main @ 03a2711의 후속 작업 트리.
- 범위: 앞선 감사에서 의미·실패 경계를 깊게 검증하지 않았던 사용자 지정 프로파일, 진단/관찰, 프로세스 식별 실패 처리.
- 기존 native/reflow/profile_pins.h 변경은 보존했다. 실제 카카오톡 변경·주입·게시를 실행하지 않았다.
- 결과: **Confirmed 5건 — Medium 3, Low 2. 모두 수정 및 회귀 검증.** Critical/High는 새로 확인하지 못했다.

## 1. Executive Summary

기본 프로파일은 유지되며, 사용자 지정 규칙에서 무시되던 토큰과 지원하지 않는 동작명, 패턴 앵커 의미를 바로잡았다. 프로세스 식별 실패를 새 세대의 증거로 취급해 복원 기록을 정리하는 경로도 막았다. 관찰 중 HWND 재사용으로 다른 PID의 노드가 섞이는 경우는 해당 노드를 제외한다.

기본 제목 마스킹 및 제목 없는 shadow 출력에서는 별도의 실제 개인정보 누출을 확인하지 못했다. 타 프로세스 노드 혼입 문제도 기존 PID mutation guard와 기본 마스킹을 감안해 Low로 평가했다. 채팅 데이터 손상·유실은 확인하지 못했다. 복원 저널의 잘못된 퇴역은 광고 UI 복구 정보에 영향을 줄 수 있어 Medium이다.

우선 수정 영역은 불확실한 식별에서 저널 보존, 프로파일 정책 검증, 사용자 지정 증거 토큰 전달이다. 조치 전 이 범위 위험도는 중간이며 조치 후 검증 범위에서는 Acceptable이다.

## 2. Project Understanding

README, 이전 감사/조치 문서, 프로파일 JSON/스키마와 CLI를 확인했다. CLAUDE.md/저장소 AGENTS.md는 없으며 대화에서 받은 개발 규칙을 적용했다.

```text
--profile → load_profile → LayoutProfile::parse_json/validate
 → Engine.profile_rule → collect_snapshot → subtree_has_token
 → evaluate_with_profile → safety gate → legacy apply 또는 shadow 결과

--dump-tree → SnapshotBuilder → target PID filter → window_detail
 → child evidence → mask_title → JSON

--off/--restore-and-exit → target discovery / process start / process snapshot
 → prune_dead_entries / retire_stale_generations → restore_all → save journal
```

기본 QML 경로의 내부 트리·EXE/DLL 핀과 사용자 지정 레거시 프로파일은 구분한다. 이번 프로파일 수정은 네이티브 QML 핀을 바꾸는 기능이 아니다. 저장 대상은 앱 복원 저널뿐이며 DB·네트워크 서비스는 이 범위의 핵심 경로가 아니다.

## 3. Audit Coverage & Limitations

CodeGraph MCP로 run_dump_tree/collect_snapshot, run_shadow/Engine::shadow, evaluate_with_profile/pattern_matches, load_profile, try_process_ids/find_pids_by_name, retire_stale_generations/restore_all의 호출·영향 범위를 확인했다. 변경 표시된 파일은 현재 디스크 소스로 보완했다.

추가 확인: CLI redaction 기본값과 no-redact 우회 의도, mask_title의 완전일치 whitelist, inspect_build의 파일명만 출력하는 정책, WindowGraph의 깊이/순환 가드, 프로파일 schema와 실제 parser 검증 범위.

- 기본 제목 마스킹은 정확한 진단 이름만 보존한다. 이름 일부가 포함된 개인 제목은 마스킹한다. shadow row에는 title 필드가 없다. 이를 새 누출 이슈로 만들지 않았다.
- WindowGraph의 보조 그래프 기능을 실제 변경 경로인 것처럼 과장하지 않았다. 실제 토큰은 Win32Backend의 subtree 탐색에서 수집된다.
- 실제 카카오톡·프로필/채팅 UI·OS의 프로세스 열거 실패를 강제로 재현하지 않았다. 합성 HWND/PID 변경과 오류 반환 seam, 실제 CLI의 잘못된 프로파일 거부를 사용했다.
- 실제 OS 실패의 빈도, 다른 Windows 버전·DPI, 장시간 부하는 측정하지 않았다. 이전 NOT_RUN 항목은 여전히 별도다.

## 4. High-Risk Issues

이 절 제목과 별개로 아래 개별 심각도는 Medium/Low다. 모두 조치 완료이며, 수정 전 근거를 기록한다.

### [PRF-001] 사용자 지정 광고 토큰을 수집 단계에서 무시

- **위치:** qt6-win32/src/snapshot.rs collect_snapshot, qt6-engine/src/state.rs shadow/apply.
- **우선순위 / 신뢰도:** Medium / Confirmed.
- **문제:** rule.child_ad_token 필드는 파싱됐지만 관찰은 항상 상수 AdFit NAS Advertisement를 탐색했다.
- **발생 조건:** 검증된 대상에 다른 child_ad_token을 가진 사용자 지정 레거시 프로파일을 사용.
- **영향:** 실제 설정 토큰이 있는 광고를 놓치거나, 기본 토큰만 있는 창을 사용자 지정 증거가 있는 것으로 판정할 수 있다. 빌드 검증을 우회하는 문제는 아니다.
- **근거:** 수정 전 새 engine 회귀가 expected=true/actual=false로 실패했다. evaluator는 이미 계산된 has_adfit_child bool만 받으므로 나중에 토큰을 고칠 수 없었다.
- **반증 확인:** rule이 Engine에 전달되는 것은 확인했지만 수집기의 상수는 바뀌지 않았다. 상위 caller나 schema가 child_ad_token을 고정값으로 제한하지 않았다. 기본 프로파일에서는 값이 같아 드러나지 않는다.
- **호출/영향:** CodeGraph의 run_shadow/watch legacy/apply → Engine → collect_snapshot → Win32Backend::subtree_has_token. dump-tree의 SnapshotBuilder도 영향.
- **수정:** collect_snapshot_with_token 및 builder 선택값을 도입하고 engine/dump-tree에 프로파일 토큰을 전달한다. 기존 기본 API/출력 필드명은 유지한다.
- **회귀:** 다른 토큰이 실제로 있을 때 shadow confirmed 및 apply 1건, 기본 토큰만 있으면 0건. FakeWin32로 양쪽을 검증했다.

### [PRF-002] 지원하지 않는 프로파일 동작명을 받아 숨김 정책으로 실행

- **위치:** qt6-core/src/profile.rs LayoutProfile::validate, evaluate.rs evaluate_with_profile.
- **우선순위 / 신뢰도:** Medium / Confirmed.
- **문제:** validator는 schema_version/hash만 확인하고 bottom_banner의 strategy/action은 검사하지 않았다. 실제 판정은 이 문자열과 무관하게 숨김 후보를 만들었다.
- **발생 조건:** 예를 들어 action=None 또는 strategy=observe_only를 가진 bottom_banner 프로파일을 명시적 legacy apply에 전달하고 나머지 광고 조건을 만족할 때.
- **영향:** 지원하지 않는 정책이 오류로 거부되지 않고 숨김 경로로 처리될 수 있다. allow_mutation=false를 명시적 --apply로 승인하는 기존 정책은 별개이며 변경하지 않았다.
- **근거:** 수정 전 action=None 프로파일 거부 회귀가 실패했다. gate는 이미 만들어진 Decision을 사용하므로 action 문자열을 다시 검사하지 않는다.
- **반증 확인:** CLI의 명시적 apply 승인은 존재하지만 읽힌 정책 문자열이 구현됐다는 증거는 아니다. schema의 bottom_banner도 단순 object라 제한이 없었다. 기본 배포 규칙은 올바르므로 기본 실행 전체의 장애로 확대하지 않았다.
- **호출/영향:** profile loader → parse/validate → Engine::eval_node → evaluate_with_profile → gate/apply. 원시 rule을 직접 넣는 공개 API도 확인했다.
- **수정:** hide_owned_popup/ShowWindowHide만 지원함을 명시적으로 검증하고 빈 토큰·유효하지 않은 높이 범위도 거부한다. raw rule 판정도 validate 실패 시 Unsupported로 끝낸다. schema/README를 보완했다.
- **회귀:** invalid action/strategy/token 파싱 거부, 실제 CLI exit 4, parser를 거치지 않은 raw rule의 hide=0을 확인했다.

### [PRF-003] 정확한 클래스 패턴과 끝 와일드카드의 의미 오류

- **위치:** qt6-core/src/profile.rs pattern_matches.
- **우선순위 / 신뢰도:** Low / Confirmed.
- **문제:** ^Qt6QWindowIcon$가 반복된 더 긴 이름을 허용하고, ^Qt6.*$는 정상 접두 클래스명을 거부했다.
- **발생 조건:** 기본 패턴 외에 정확한 클래스명 또는 끝 와일드카드를 사용하는 사용자 지정 프로파일.
- **영향:** 사용자 지정 클래스 필터가 의도보다 넓거나 좁아진다. 다른 소유자·빌드·광고 증거 게이트는 남아 있어 이것만으로 임의 창을 숨기지 않는다.
- **근거:** 수정 전 exact class 회귀가 실패했다. 기존 구현의 마지막 text.ends_with 검사에는 실제로 소비한 구간과 와일드카드 위치가 반영되지 않았다.
- **반증 확인:** 기본 ^Qt6.*QWindowIcon$는 기존에도 정상 사례를 처리했다. 문제는 최소 패턴 언어에서 지원한다고 문서화한 다른 조합이다. 일반 regex 전체 지원을 새로 약속하지 않는다.
- **호출/영향:** CodeGraph의 evaluate_with_profile → pattern_matches, target/owner class 둘 다 사용.
- **수정:** 와일드카드가 없는 경우 anchor 조합을 분리하고, 끝 wildcard/끝 literal을 남은 문자열에 적용한다.
- **회귀:** 반복 이름·끝 wildcard·겹치는 literal 사례 및 작은 독립 백트래킹 오라클을 이용한 4,960개 pattern/text/anchor 조합 대조.

### [OBS-001] 알 수 없는 프로세스 식별을 새 세대로 보고 복원 기록 정리

- **위치:** commands/restore.rs, RestoreJournal::retire_stale_generations, process.rs try_process_ids.
- **우선순위 / 신뢰도:** Medium / Confirmed (코드 흐름·실패 seam; 실제 OS 실패 미재현).
- **문제:** 타깃 PID 또는 시작 시각 조회가 실패해 0인 상태도 retire_stale_generations에 들어가 기존 항목을 restored=true로 닫았다. 프로세스 열거 역시 First/Next 실패 종류를 버리고 부분/빈 집합을 Some으로 반환할 수 있었다.
- **발생 조건:** 복원 시 일시적인 프로세스 탐색/시작 시각 실패 또는 정상 종료가 아닌 열거 오류. PID가 0이거나 start=0은 확정된 새 세대가 아니다.
- **영향:** 사용자 채팅 파일이 아닌, 나중에 다시 복원할 수 있던 앱 자체 저널 정보가 퇴역·저장될 수 있다. 실제 API 오류 발생 빈도는 측정하지 않았다.
- **근거:** unknown (0,0)/(42,0)에서 기존 42/123 항목을 닫는 기존 비교 조건과 run_restore의 무조건 retire 호출. Process32First/Next의 is_ok만 보던 경로도 확인했다.
- **반증 확인:** prune_dead_entries의 None 보호는 있었지만 바로 다음의 retire 호출은 보호되지 않았다. restore_all의 PID/start guard는 이미 restored=true가 된 기록을 되살리지 못한다. 정상적으로 빈 프로세스 목록을 확인한 경우는 별도로 AlreadyGone 처리할 수 있다.
- **호출/영향:** CodeGraph의 discover/find_pids → try_process_ids, run_restore/watch restart → retire_stale_generations → journal save.
- **수정:** 중앙 저널 함수가 PID/start 미확인 시 퇴역을 거부하고 restore 준비 경로도 같은 정책을 따른다. ERROR_NO_MORE_FILES만 정상 열거 완료로 인정하고 다른 오류는 None. 단발 복원 저널 저장 오류도 exit 5로 전달한다.
- **회귀:** 알 수 없는 identity에서 pending 보존, 확정된 다음 세대/확정된 빈 목록에서는 정상 정리, 정상 열거 종료와 access-denied/부분 실패 결과 구분.

### [OBS-002] 최초 PID 필터 뒤 HWND 재사용으로 다른 프로세스 노드 혼입

- **위치:** qt6-win32/src/snapshot.rs collect_snapshot.
- **우선순위 / 신뢰도:** Low / Confirmed (합성 TOCTOU fixture 및 코드 흐름).
- **문제:** window_pid는 타깃을 돌려줬지만 뒤의 window_detail에서 PID가 달라진 경우에도 자식 탐색과 결과 추가를 계속했다.
- **발생 조건:** 두 조회 사이 기존 창이 파괴되고 HWND 번호가 다른 프로세스의 창에 재사용됨.
- **영향:** 타 프로세스의 노드가 진단/관찰에 섞일 수 있다. no-redact 진단에서는 해당 제목이 출력될 여지가 있다. 실제 개인 제목 노출을 재현한 것은 아니다.
- **근거:** 첫 필터와 detail 사이 재확인이 없었다. fixture는 첫 PID=42/detail PID=43을 반환하며 foreign subtree 접근은 panic하도록 해 제외 순서를 검증한다.
- **반증 확인:** Engine::apply에는 PID gate/직전 재확인이 있어 타 프로세스 은닉으로 확대하지 않았다. 기본 제목 마스킹도 존재한다. 다만 이 보호는 수집 결과와 자식 탐색의 PID 경계를 보장하지 않는다.
- **호출/영향:** dump/shadow/apply → collect_snapshot → window_detail → child scan. dump-tree output 및 관찰 행의 범위.
- **수정:** detail PID 불일치 시 incomplete로 기록하고 자식 탐색/결과 추가 전에 건너뛴다.
- **회귀:** 반환 노드 0, incomplete=1, adfit_probes=0, foreign subtree 접근 없음.

## 5. Potential Functional Gaps

- **추가 보강:** 프로파일 메타데이터 확인 후 파일이 커져도 실제 읽기를 MAX_PROFILE_BYTES+1로 제한했다. 무한 reader와 잘못된 UTF-8 회귀를 추가했다. 실제 파일 성장 사고를 확인했다고 주장하지 않는다.
- **추가 보강:** 좌표 차이를 i64로 계산하고 기존 Rect::height의 saturating 동작을 사용했다. 극단 signed 좌표에서 panic 없이 관찰만 하는 테스트를 추가했다. 실제 데스크톱에서 해당 극단 좌표를 재현하지 않아 별도 운영 장애 이슈로 세지 않았다.
- JSON schema는 규칙의 지원 값/필수 필드를 문서화하지만 런타임 parser가 JSON Schema 전체의 모든 제약을 실행하는 것은 아니다. 높이 상한/하한의 순서는 런타임 검증에 포함된다.

## 6. Documentation Mismatches

README/schema에 지원하는 bottom_banner 동작, 최소 패턴 언어, custom token 적용 범위와 기존 has_adfit_child 필드 의미를 추가했다. CLI help의 watch 기본 적용 의도·시작프로그램 tray 등록 설명을 실제 정규화/영속 설정 정책에 맞췄다. 기존 마스킹이 동작하지 않는다고 주장하지 않는다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

OBS-001 기록 보존, PRF-002 지원 정책 검증 — 조치 완료.

### Phase 2 — Stability

PRF-001 token 전달, PRF-003 패턴 의미, OBS-002 PID 재검사 — 조치 완료. 프로파일 읽기 상한/좌표 계산 보강도 포함했다.

### Phase 3 — Structural

공통 rule validation, custom-token snapshot API, process snapshot 종료 seam, restore 준비 helper를 통해 실패를 직접 테스트한다. 기존 API와 기본 프로파일 동작을 유지했다.

## 8. Test Recommendations

실행 완료 검증은 아래와 같다.

- 수정 전 unit 테스트: exact class 및 unsupported action 회귀가 실제 실패. 수정 전 engine custom-token 회귀도 실제 실패. 로그는 target/audit-profile-before-core.log 및 target/audit-profile-before-engine.log.
- cargo test --workspace --offline --locked: 수정 후 전체 통과. fake/단위/실제 CLI/프로세스 경계 검증을 포함한다.
- cargo clippy --workspace --all-targets --offline --locked -- -D warnings: 통과.
- cargo test -p qt6-app --example sign_update --offline --locked: 4/4 통과.
- cargo build --release --offline --locked -p qt6-app -p qt6-updater: 통과.
- 최종 cargo fmt --all -- --check와 git diff --check, JSON 구문 및 PowerShell fixture 검사: 통과.

추가 실기 테스트 권장 사항(미실행):

- **End-to-End / Regression:** 테스트용 대상 앱에서 사용자 지정 토큰이 있는 팝업과 기본 토큰만 있는 팝업을 함께 생성한다. shadow는 전자만 후보로 보고하고 명시적 legacy apply는 전자만 숨겨야 한다. 복원 후 원래 표시 상태로 돌아와야 한다.
- **Integration / Error Resilience:** 복원 기록이 있는 상태에서 프로세스 시작 시각 조회 실패와 열거 중 access-denied를 각각 유도한다. 기록은 pending으로 남아야 하며, 정상 조회를 회복한 뒤 복원할 수 있어야 한다. 정상 빈 열거는 AlreadyGone으로 정리해야 한다.
- **Concurrency / Platform-specific:** 지원 Windows 환경에서 대상·비대상 테스트 프로세스의 창을 반복 생성·파괴하며 dump/shadow를 실행한다. PID가 바뀐 노드는 수집에서 제외되고 비대상 창에는 변경이 없어야 한다. 여러 DPI와 음수 모니터 좌표에서도 동일하게 확인한다.

실제 카카오톡 실행/복원, Windows API 열거 오류 유도, 실제 다중 앱 HWND churn은 NOT_RUN이다. 이 단계는 사용자 데이터와 분리한 별도 실기 환경에서 확인해야 한다. 외부 dependency 설치·실제 비밀키 사용·릴리스 게시는 하지 않았다.

## 9. Final Assessment

| 항목 | 조치 후 | 근거 |
| --- | --- | --- |
| Functional Correctness | Acceptable | 사용자 지정 token/pattern/policy 및 실제 CLI의 잘못된 입력 거부 회귀 |
| Runtime Stability | Acceptable | 읽기 상한·극단 좌표·열거 오류 경계를 보강. 실제 장시간 동작은 별도 |
| Data Integrity | Acceptable | 미확인 세대에서는 복원 기록 보존. 채팅 데이터 유실 미관측 |
| Error Resilience | Acceptable | 모호한 identity와 부분 열거를 정상 완료로 사용하지 않음 |
| Cross-platform Robustness | Acceptable | Windows 테스트 통과. 다른 OS/다른 Windows 환경은 확장 검증 아님 |
| Test Confidence | Acceptable | 세 기존 결함의 수정 전 실패와 수정 후 회귀, 독립 pattern 오라클. 실제 OS failure는 미실행 |

우선순위였던 **불확실한 세대의 기록 보존**, **프로파일 동작 검증**, **사용자 지정 광고 토큰 전달**은 완료했다. 이번까지의 감사가 모든 미래 입력·환경의 무결함을 뜻하지는 않는다.
