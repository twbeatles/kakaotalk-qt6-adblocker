# kakaotalk-qt6-adblocker

Qt6 기반 카카오톡 PC 베타(`KakaoTalkUI.exe`)의 하단 포커스보드 배너를
외부 Win32 `SW_HIDE`만으로 숨기는 Rust 도구. 인프로세스 주입·메모리 패치·
트래픽 조작을 하지 않는다. 기본 실행은 관찰 전용(`--shadow`)이며,
미검증 빌드에서는 어떤 변경도 하지 않는다(fail-closed).

상세 설계: [docs/ARCHITECTURE_AND_HANDOFF_PLAN.md](docs/ARCHITECTURE_AND_HANDOFF_PLAN.md),
실행 가능성 판정: [docs/FEASIBILITY.md](docs/FEASIBILITY.md),
출처·라이선스: [docs/PROVENANCE.md](docs/PROVENANCE.md).

## 요구 사항

- Windows 10/11 64-bit, Rust 1.88+ (edition 2021)
- 실행 중인 Qt6 카카오톡 베타 (`KakaoTalkUI.exe`)

## 빌드

```powershell
cargo build --release
```

산출물: `target/release/kakaotalk-qt6-adblocker.exe`,
`target/release/qt6-updater.exe` (업데이트 헬퍼, 앱과 같은 폴더에 둔다).
품질 게이트: `scripts/dev_check.ps1` (fmt + clippy + test),
읽기 전용 실측: `scripts/smoke_check.ps1`.

## 사용법

```powershell
# 준비 상태 확인
.\kakaotalk-qt6-adblocker.exe --self-check

# 타깃 요약
.\kakaotalk-qt6-adblocker.exe --inspect

# 관찰 전용 (기본 모드, 변경 0건)
.\kakaotalk-qt6-adblocker.exe --shadow

# 검증된 광고 창만 은닉 (단일 인스턴스 확보 후 실행)
.\kakaotalk-qt6-adblocker.exe --apply

# 상주 모드: 이벤트 기반 관찰 루프 (Ctrl+C로 종료 시 복원)
.\kakaotalk-qt6-adblocker.exe --watch
# 상주 + 적용: 검증된 광고만 지속적으로 은닉 (변경 동작)
.\kakaotalk-qt6-adblocker.exe --watch --apply

# 복원 후 종료 (영속 저널에서 소유분만 복원)
.\kakaotalk-qt6-adblocker.exe --restore-and-exit

# 업데이트 확인 / 업데이트 적용 (종료 후 헬퍼가 교체)
.\kakaotalk-qt6-adblocker.exe --check-update
.\kakaotalk-qt6-adblocker.exe --update

# 로그인 시작프로그램 등록/해제/확인 (등록은 관찰 전용 --watch)
.\kakaotalk-qt6-adblocker.exe --register-startup
.\kakaotalk-qt6-adblocker.exe --startup-status
.\kakaotalk-qt6-adblocker.exe --unregister-startup
```

종료 코드: `0`=정상, `2`=지원 외 OS, `3`=미검증 빌드,
`4`=관찰 오류, `5`=복원 실패, `6`=권한·타깃 검증 실패.

## 크레이트 구성

```text
crates/qt6-core    순수 판정 로직·데이터 모델 (I/O 없음)
crates/qt6-win32   Win32 관찰·안전 액션·프로세스·단일 인스턴스
crates/qt6-engine  타깃 검증·안전 게이트·복원 저널·상태 기계
crates/qt6-app     CLI·설정·업데이트 클라이언트
crates/qt6-updater 셀프 업데이트 헬퍼 (원자적 교체·백업·롤백)
```

`qt6-updater`와 `qt6-app/src/update`는 기존 저장소
`D:\twbeatles-repos\kakaotalk-pc-adblock-py`의 자동업데이트·뼈대 코드를
독립 이름·독립 채널로 이식한 것이다. 파일별 출처는
[docs/PROVENANCE.md](docs/PROVENANCE.md) §3을 본다.

## 자동 업데이트 채널 개설 절차

출시 전에는 서명키가 없어 업데이트가 fail-closed 로 거부된다.
릴리스할 때:

1. ed25519 서명키를 생성하고 공개키(base64)를
   `crates/qt6-app/src/config.rs`의 `UPDATE_PUBLIC_KEY_B64`에 넣는다.
2. 릴리스마다 `update.json`(`payload`+`signature`)을 서명해
   GitHub Releases에 `update.json`으로 게시한다.
   페이로드 형식은 `crates/qt6-app/src/update/manifest.rs`를 본다
   (릴리스 태그 `vX.Y.Z`, 아티팩트 `kakaotalk-qt6-adblocker.exe`,
   `sha256`, `size`, 선택 `expires_at`).
3. 서명은 Python과 바이트 동일해야 한다:
   `json.dumps(payload, ensure_ascii=False, sort_keys=True,
   separators=(",", ":"))` 후 서명.
4. `qt6-updater.exe`를 앱과 같은 폴더(또는 릴리스 ZIP)에 함께 배포한다.
   헬퍼 프로토콜 불일치 시 업데이트가 거부된다.

## 테스트

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
# 또는: scripts/dev_check.ps1
```

`tests/oracle/contract_cases.json`은 구현과 독립된 정답표다
(분류 엔진 출력으로 정답을 만들지 않는다). 현재 12케이스:
C01/C02(확인), B01/B02(경계), E01/A01(약한 신호), N01-N03/N05/N06/N08(정상 UI).

## 안전 불변조건 요약 (전문은 `QT6_QUALITY_GATES.md`)

- I01 기본 읽기 전용, I02 미검증 빌드 무조작, I03 PID 범위 제한,
  I04 정상뷰 무조작, I05 UIA-only 무조작, I06 불완전 관찰 무조작,
  I07 강한 판정 복합 신호, I08 저널 소유분만 복원,
  I09 핸들 재사용 펜스, I10 버전 드리프트 시 중단,
  I11 자원 상한, I12 COM MTA 후크 스레드,
  I13 창 제목 마스킹 덤프, I15 경쟁 뮤테이터 중단, I16 respawn 차단기.

## 한계 (정직한 기록)

- 하단 배너만 `SUPPORTED_SPOT` 후보. 리치팝은 `DETECTION_ONLY`,
  메인뷰 내부 리사이징은 `UNSUPPORTED`.
- 복원 저널은 인메모리다: 프로세스 강제 종료 시 숨긴 창이 남을 수 있다.
  이 경우 카카오톡을 재시작하면 광고 창이 재생성된다.
- 실기 검증(`kakao-beta-real`)은 승인된 사용자 세션에서만 수동 수행한다.
