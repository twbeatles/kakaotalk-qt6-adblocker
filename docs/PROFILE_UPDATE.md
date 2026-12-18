# 카카오톡 업데이트 대응 플레이북 (PROFILE_UPDATE.md)

카카오톡 PC가 자체 업데이트된 뒤 차단이 멈췄을 때의 진단·복구 절차다.
목표: **서명 신뢰 경로로 자동 유지**되는지 확인하고, 안 되면 **수동 핀 갱신**으로 복구한다.
판정 변경(게이트 완화)은 절대 하지 않는다.

## 1. 정상 케이스: 손댈 것 없음

카카오톡이 `Kakao Corp.` 서명을 유지한 채 업데이트되면, 해시 핀이 깨져도
`trusted_signer` 신뢰로 차단이 그대로 이어진다 (`verifier.rs`).
QML 구조가 바뀌지 않았다면 레이아웃 정리도 계속 동작한다.
동작 확인: 트레이 상태가 "하단 광고 영역 제거 · 채팅 목록 확장 중"이면 끝이다.

## 2. 증상별 진단

| 증상 | 의미 | 조치 |
|---|---|---|
| 트레이 "미검증 빌드, 관찰 전용" + 로그 `unverified build pid=...` | 해시 불일치 + 서명자 불신뢰 (서명 변경·exe 교체·변조 중 하나) | §3으로 |
| 트레이 "레이아웃 정리 중단" 반복 + `layout_error` | 서명은 통과, QML 구조·지오메트리 펜스 거부 (화면 구조 변경) | §4로 |
| `--inspect`의 `verified: true` | 검증 통과. 차단 문제는 업데이트와 무관 | 일반 이슈로 다룬다 |
| 트레이 "카카오톡 메인 화면이 아닙니다" 지속 + runtime.log `validate:ambiguous:no-main-content` | 잠금·로그인 화면이거나, 약 2시간 넘게 이어지면 `mainWindowContent` id 변경 가능성 | 잠금 해제 후에도 계속되면 §4 |
| 업데이트와 무관하게 절전 복귀 직후 `RESTORE_FAILED` | 메인 콘텐츠 재생성으로 소유 Loader 소실 (ISSUE-032) | v0.1.16+는 자동 재시도. 구버전은 카카오톡 재시작 |

로그의 `unverified build pid=... exe=... sha256=... signer=...` 한 줄이
새 릴리스의 핀 후보다. 해시·서명자만으로 충분하고 경로 전체는 기록하지 않는다.

## 3. 새 해시 핀 (서명자는 같은데 해시만 바뀐 경우)

`--inspect --json`의 `observed_sha256`을 새 핀으로 쓴다. 서명자가
`trusted_signer`와 다르면 서명 변경이므로 먼저 카카오톡 공식 배포 여부를 확인한다.

1. `profiles/`에 새 JSON을 만든다 (기존 파일은 남긴다).
   `schema_version: 1`, `profile_id`·`channel`·`binary.product_version` 갱신,
   `binary.sha256`에 관측 해시, `rules`는 그대로 복사한다.
   `profiles/schema.json`과 대조한다.
2. `scripts/experimental/reflow-profile.json`의 `sha256`과 `qt_dll_sha256` 4종을
   같은 폴더의 DLL 실측값으로 갱신한다 (런타임 핀이 우선이지만 빌드 폴백도 맞춘다).
3. `scripts/build_native_reflow.ps1` 실행 → `profile_pins.h` 재생성 +
   6종 셀프테스트 + `--test-gates` + sha oracle 통과 확인.
4. `cargo test --workspace`, `cargo fmt --check`, `cargo clippy -D warnings` 통과 확인.
5. `load_profile`은 빌드 내장 프로파일 1개만 쓰므로, 기본 프로파일 교체는
   `runtime/profile.rs`의 `include_str!` 경로를 새 파일로 바꾼다.
   (`--profile` 명시 지정은 진단용이며 상주·시작프로그램 경로는 내장값을 쓴다.)

## 4. 화면 구조 변경 (펜스 거부)

`--shadow` + `--dump-tree`로 새 구조를 관측하고, `validate.c` 펜스 중 어느 것이
거부하는지 `--test-gates` 변형 케이스로 좁힌다.
클래스·부모 체인 변경은 `validate.c` + canned 게이트 케이스를 함께 고치고,
지오메트리 상한(`LOADER_MIN/MAX_HEIGHT` 등)은 실측 분포로만 조정한다.
판정 완화(클래스 생략·크기 무시)는 금지다. 거부 사유가 해소되지 않으면
관찰 전용으로 두고 릴리스하지 않는다 (`QT6_QUALITY_GATES.md`).

## 5. 호환성 계약 (바꾸면 함께 바꿀 것)

- 상태 문자열: `reflow_proto.h` (`ST_*`) ↔ `state.rs` (`CLEAN_FINAL_STATES`,
  `STATE_LOADER_REPLACED`). 알려진 정상 종료 외의 상태(미래 문자열 포함)는
  잔재로 취급한다 — 새 상태를 추가할 때는 정상 종료 집합을 명시적으로 갱신한다.
- 프로토콜: `REFLOW_PROTOCOL` ↔ `protocol.rs` (`protocol_matches_native_header` 테스트).
- 중단 파일: 세션 id 내용 + 레거시 `restore-and-detach` 브로드캐스트 유지.
  새 형식을 도입하면 구버전 홀더가 무시하지 않는지 확인한다.
- 핀 3원소: `profiles/*.json` ↔ `scripts/experimental/reflow-profile.json` ↔
  `profile_pins.h` (빌드 스크립트가 생성). 셋 중 하나만 바꾸지 않는다.
- 빌드 순서: `qt6-updater` → `qt6-app` (앱에 내장 폴백으로 들어간다).
  `scripts/new_release.ps1`·CI `release.yml`·`docs/RELEASE.md`가 같은 순서를 쓴다.

## 6. 업데이터(`qt6-updater.exe`) 분실 시

증상: `--update`/트레이 설치가
"qt6-updater.exe 헬퍼를 찾을 수 없습니다 (확인한 위치: …)"로 실패한다.
원인: 단독 exe 복사, 사용자 삭제, 백신 격리 등.

- 자동 복구: 옆 폴더 사본이 우선이고, 없으면 앱에 내장된 사본을
  스테이징한 뒤 프로토콜 프로브(`--protocol-version`)로 검증하고 쓴다.
  내장 사본은 서명된 설치본의 일부라 매니페스트 해시로 무결성이 보장된다
  (별도 서명 불필요). 둘 다 없으면(개발 빌드 등) 복구 안내와 함께 실패한다.
- 수동 복구: 최신 ZIP을 새로 받아 두 파일을 함께 두거나, 백신 격리함을 확인한다.
  `--self-check`의 `updater` 항목(adjacent/embedded/missing)으로 상태를 확인한다.
- 릴리스 절차와 연결: 앱 빌드 전에 업데이터를 먼저 빌드해야 내장된다
  (CI `release.yml`·`scripts/new_release.ps1`·`docs/RELEASE.md` 모두 updater-first 순서).
  순서를 바꾸면 내장 폴백이 비활성화되므로 순서를 유지한다.
