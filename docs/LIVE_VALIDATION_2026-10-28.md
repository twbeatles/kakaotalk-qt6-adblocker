# 실행 중인 카카오톡 실기 검증 — 2026-10-28 KST

> 후속 반증: 사용자가 확인한 화면에서는 광고 HWND를 숨긴 뒤에도 흰 하단 공간이
> 남았다. 아래 PASS는 HWND 표시 상태와 복원만 뜻하며, 채팅 목록 확장 또는
> 빈 공간 제거의 성공을 뜻하지 않는다. 이후 사용자 승인하에 별도 실험 도구로
> 내부 QML Loader를 숨겨 목록 확장을 실증했고, 후속 요청으로 새 기본 EXE에 포함했다.
> 원인과 적용 결과는 [QML 레이아웃 조사](REFLOW_INVESTIGATION_2026-10-28.md)를 참조한다.

## 확인 결과

`KakaoTalkUI.exe` 26.9.2.447의 하단 광고 전용 HWND를 실제로 숨기고,
복원 후 다시 숨기는 검증을 통과했다. 마지막 상태는 광고 창 숨김이다.
이는 Win32 표시 상태 관찰 결과이며, 스크린샷에 의한 픽셀 검증은 수행하지 않았다.

- 타깃 SHA-256: `3D9DC1F71D93920E872FBE4F4A0DB0028A9C8FF489C06F1F0EB837A83BB317C9`
- OS Authenticode 검증: Valid. 기존 프로파일의 해시와 일치.
- 메인 HWND: `134160`, 광고 HWND: `199652`, 관찰 당시 PID: `5708` (단일 세션 예시, 세션별 변동. 판정 규칙에 하드코딩하지 않는다).
  이 값들은 해당 실행 세션의 관찰값이며 탐지 규칙에 하드코딩하지 않는다.
- 광고 구조: `Qt6103QWindowIcon`, 메인 창 소유, `WS_EX_NOACTIVATE`,
  `AdFit NAS Advertisement` 자식, 높이 125px.
- 전후 관계: 광고 `visible=true → false → true → false`.
- 숨김 후 5초 관찰, 복원 검증, 재적용 검증: PASS.
- 메인 창의 표시 상태 및 사각형 유지: PASS.
- 섀도우 변경 횟수: 0. 적용은 확인된 광고 1개에만 수행.

원본 구조 검증 결과는 로컬 `evidence/private/live-apply-check.json`에 저장한다.
공유 가능한 요약은 [public evidence](../evidence/public/live-2026-10-28.json)에 있다.

## 반증 및 수정

1. **기존 탐지가 현재 버전에 실패한다는 가정은 재현되지 않았다.**
   기존 EXE도 광고 1개를 탐지했고 실제 숨김·복원이 가능했다.
   따라서 탐지 조건이나 빌드 검증 조건을 완화하지 않았다.
2. **실행 위치에 따른 실패는 재현됐다.** 기존 EXE를 저장소 밖 임시 폴더에서
   실행하면 `profile read failed`와 종료 코드 4가 발생했다.
   기본 프로파일을 EXE에 포함하도록 수정했고, 같은 위치에서 새 EXE의
   `--inspect` 및 실기 적용·복원을 통과했다.
3. **사용자 지정 프로파일 오류는 대체하지 않는다.** 파일 누락·잘못된 JSON은
   종료 코드 4를 유지한다. 세 개의 CLI 회귀 테스트로 확인했다.
4. **해시 검증 우회 여부를 실기 검사했다.** SHA-256을 전부 0으로 바꾼 유효한
   프로파일의 `--apply`는 종료 코드 3으로 중단됐다.
5. **최소화 상태를 성공으로 계산하지 않는다.** 메인 창 최소화 시 광고가
   `OBSERVE_ONLY`로 관찰됐고, 실기 스크립트는 적용 전에 실패했다.
   사용자가 창을 펼친 다음 동일 스크립트의 전체 검증을 통과했다.

## 코드 검증과 재실행

동시에 진행 중인 다른 세션의 트레이 변경과 분리하기 위해 `dc2eb91` 소스에
이번 프로파일 수정 및 CLI 테스트만 반영한 임시 빌드용 복사본을 사용했다.
별도 Git 브랜치나 worktree는 만들지 않았다. 그 소스에서 다음이 통과했다.

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`: 75 passed, 0 failed.

검증한 EXE와 업데이트 헬퍼의 복사본은 로컬 `target/live-verified/`에 둔다.
이 EXE에는 다른 세션의 트레이 변경이 포함되지 않는다.

```powershell
# 현재 표시된 광고를 숨김 → 복원 → 재적용. 실행 위치와 무관하게 검사한다.
.\scripts\live_apply_check.ps1 -Binary .\target\live-verified\kakaotalk-qt6-adblocker.exe -Apply -KeepApplied

# 광고가 다시 나타날 때도 지속적으로 관찰·적용 (Ctrl+C로 복원 후 종료)
.\target\live-verified\kakaotalk-qt6-adblocker.exe --watch --apply

# 상주 모드가 실행 중이지 않을 때 원상 복원
.\target\live-verified\kakaotalk-qt6-adblocker.exe --restore-and-exit
```

검증 스크립트는 보이는 광고가 있어야 시작한다. 이미 적용한 상태에서는
먼저 복원하거나 카카오톡이 광고를 다시 표시한 뒤 실행한다.

## 검증 범위

한 실행 세션의 독립 하단 광고 창에 대한 검증이다. 광고 다운로드 차단,
빈 공간 제거, 다른 DPI/버전, 리치 팝업, 재로그인, 업데이트 및 장시간 재등장
상황은 이번 결과로 검증했다고 주장하지 않는다.
REA MCP 분석 도구는 이 세션에 연결되지 않았으며, 위 결과는 프로젝트의
Win32 관찰·적용·복원 명령 및 Windows 파일 메타데이터로 수집했다.
