# AGENTS.md — kakaotalk-qt-adblocker 작업 규칙

이 파일은 이 저장소에서 작업하는 모든 코딩 에이전트에게 적용된다.
프로젝트 설명은 `CLAUDE.md`, 품질 게이트 정의는 `QT6_QUALITY_GATES.md`를 본다.

## 1. 범위와 금지

- Windows 10/11 64-bit 전용이다. 비 Windows 경로를 추가하지 말고,
  기존 `#[cfg(windows)]` + 종료 코드 2 거부를 유지한다.
- 위험한 destructive 명령 금지: 강제 푸시, 히스토리 재작성, `rm -rf`식 정리,
  실행 중인 카카오톡·사용자 데이터 변경.
- production 데이터·실제 사용자 파일을 건드리지 않는다. 검증은 `FakeWin32`와
  `%TEMP%` 격리 경로로 한다.
- 감사·진단에 필요 없는 의존성 설치 금지.

## 2. 완료 조건 (필수 게이트)

작업을 끝내기 전에 아래를 직접 실행하고 결과를 확인한다:

```powershell
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

- `native/` 변경 시: `.\scripts\build_native_reflow.ps1` +
  `--protocol-version`(`qt6-reflow/3` 확인) + `--test-gates`도 실행한다.
- 실패한 테스트를 `-k` 제외·`#[ignore]`·주석 처리로 우회하지 않는다.
  깨진 테스트는 요구사항으로 보고 코드를 고친다.
- 실행하지 않은 테스트·빌드를 실행했다고 쓰지 않는다.

## 3. 안전 코드 규칙

- 광고 은닉·복원 변경은 `MutationSafetyGate`와 `Engine::{apply, restore}`를 통해서만 한다.
  우회 경로를 신설하지 않는다.
- 저널을 읽는 진입점을 추가하면 `Engine::prepare_generation`을 먼저 호출한다.
  `prune_dead_entries`·`retire_stale_generations`를 호출자에 직접 흩뿌리지 않는다.
- `restore_journal`·설정 파일은 원자 저장(임시파일 + rename + fsync) + 손상 시
  `.corrupt-<ts>.bak` 격리 + 보관 상한 패턴을 따른다.
- 뮤텍스·잠금은 `Global\` 우선 + `Local\` 폴백(`MutexScope`) 패턴을 따른다.
  세션 범위를 축소하는 변경은 `PROJECT_AUDIT.md` ISSUE-003을 먼저 읽는다.
- 종료 코드는 `main.rs` 규격(0~6)을 유지하고, 새 실패 모드에는 4·5·6 중 하나를 배정한다.
- 로그·JSON 출력·테스트 픽스처에 창 제목·채팅·경로 등 PII를 포함하지 않는다
  (CI privacy scan이 추적 파일을 검사한다).

## 4. 테스트 규칙

- 버그 수정에는 회귀 테스트를 동반한다: 저널 세대 격리·복원 펜스·락 생사 확인처럼
  입력 조건과 기대 결과를 명시한 케이스로 작성한다 (막연한 "테스트 추가" 금지).
- `QT6_QUALITY_GATES.md` 용어를 준수한다: synthetic fixture만으로 `SUPPORTED_SPOT`·`PASS`를
  주장하지 않고, 광고 미노출 실행을 성공으로 기록하지 않는다.
- 전역 상태(`%TEMP%` 락, 뮤텍스명)를 쓰는 테스트는 이름 충돌을 피하고(테스트 전용 이름),
  파일 공유 테스트는 직렬화한다.
- 동시성 의심 코드는 단일 스레드 재현 + 멀티 스레드 경합 테스트를 함께 둔다.

## 5. 문서·커밋

- 사용자 문구에 영향을 주는 동작 변경(복원 보장·제한·종료 코드)은 `README.md`도 함께 고친다.
- 감사 문서(`PROJECT_AUDIT.md`)의 이슈 번호·상태(§10)와 어긋나는 변경은 먼저 문서를 갱신한다.
- 메시지가 필요하면 한국어로 1~2줄, 명령형 요지로 쓴다. 커밋 전 `git status`로 범위를 확인하고
  무관한 변경을 섞지 않는다. 사용자가 요청하지 않으면 커밋·푸시하지 않는다.
