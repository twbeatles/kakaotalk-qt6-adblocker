# KakaoTalk Qt6 AdBlocker (`kakaotalk-qt6-adblocker`)

> **새로운 Qt6 기반 카카오톡 PC 베타 전용 비침습적·무손상 하단 배너 광고 차단기**  
> DLL 인젝션, 메모리 변조, 네트워크 패킷 가로채기 없이 **순수 외부 Win32 API 제어**만으로 광고를 안전하게 은닉합니다.

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20(64--bit)-lightgrey.svg)]()
[![Rust](https://img.shields.io/badge/Rust-1.88%2B-orange.svg)]()
[![Target](https://img.shields.io/badge/KakaoTalk-Beta%20(Qt6)-yellow.svg)]()

---

## 📌 카카오톡 베타 버전(Qt6) 전용 안내

> [!IMPORTANT]
> **본 프로그램은 새롭게 리뉴얼된 Qt6 프레임워크 기반의 카카오톡 PC 베타 버전(`KakaoTalkUI.exe`) 전용입니다.**
>
> - **적용 대상:** 최신 카카오톡 PC **베타 버전** (`KakaoTalkUI.exe`, Qt6 기반)
> - **현재 검증 프로파일:** v26.9.2.447 (및 구조 호환 빌드)
> - **적용 불가 대상:** 기존 카카오톡 정식 버전 (`KakaoTalk.exe`, 구형 MFC/Win32 UI 기반)  
>   *(※ 기존 MFC 기반 구버전은 구조가 완전히 다르므로 기존 Win32 전용 차단기를 사용하셔야 합니다.)*

카카오톡이 차세대 UI 프레임워크로 Qt6를 채택함에 따라, 기존의 윈도우 핸들(HWND) 계층 및 컨트롤 트리가 완전히 재설계되었습니다. 본 프로젝트는 이 새로운 Qt6 베타 환경을 정밀 분석(REA 역공학)하여 구현된 독립 솔루션입니다.

---

## ✨ 이 프로젝트가 하는 일

### 1. 외부 비침습적 무손상 광고 차단 (No-Injection, No-Patch)
- **인프로세스 주입 없음 (No DLL Injection):** 카카오톡 프로세스 내부에 코드를 삽입하거나 스레드를 생성하지 않습니다.
- **메모리 패치 없음 (No Memory Patching):** 실행 코드나 메모리 바이트를 강제로 수정하지 않아 보안 솔루션 탐지 및 런타임 크래시를 방지합니다.
- **네트워크 무조작 (No MITM / Proxy):** 로컬 프록시나 패킷 변조를 사용하지 않아 네트워크 지연이나 인증서 경고가 발생하지 않습니다.
- **안전한 외부 Win32 제어:** 카카오톡 메인 윈도우가 소유한 독립 광고 창(Top-Level Owned HWND)만을 식별하여 외부에서 `ShowWindow(SW_HIDE)`로 화면에서 숨깁니다.

### 2. 100% 무결한 원상 복원 보장
- 프로세스 종료 시, 혹은 복원 명령(`--restore-and-exit` 또는 `--off`) 호출 시 `ShowWindow(SW_SHOWNA)`를 전송하여 카카오톡을 재시작할 필요 없이 **원래 광고 화면으로 즉시 100% 복원**됩니다.
- 본 도구가 직접 숨긴 창만 메모리 저널(RestoreJournal)에 기록하여 관리하므로, 사용자가 띄운 다른 정상 창에 절대 영향을 주지 않습니다.

### 3. 정밀한 5중 복합 신호 판정 (오탐 원천 차단)
정상 대화창이나 알림 팝업이 오탐으로 숨겨지는 일이 없도록 다음 **5가지 강한 신호가 모두 일치할 때만** 광고로 최종 판정(`CONFIRMED_AD`)합니다:
1. `GW_OWNER`가 '카카오톡' 메인 윈도우에 속함
2. 윈도우 클래스가 Qt6 윈도우 규격(`Qt6...QWindowIcon`)임
3. 확장 스타일에 `WS_EX_NOACTIVATE`가 활성화되어 있음
4. 자식 컨트롤 트리에 `AdFit NAS Advertisement` 식별 토큰을 포함함
5. 기하학적 배치가 메인 창 하단 광고 영역(고정 높이 약 125px)과 일치함

### 4. 안전 최우선 Fail-Closed 아키텍처
- **기본 실행 모드는 관찰 전용(`--shadow`):** 아무 옵션 없이 실행하면 어떤 창도 숨기지 않고 안전하게 상태만 진단(변경 0건 보장)합니다.
- **미검증 빌드 무조작:** Authenticode 서명 유효성(OS 신뢰 체인)이나 SHA-256 해시 핀이 프로파일과 일치하지 않거나, 스냅샷 관찰이 불완전할 경우 모든 변경을 자동으로 중단합니다.

---

## 🚀 빠른 시작 가이드 (Quick Start)

### 가장 추천하는 실사용 방법

기본 검증 프로파일은 EXE에 포함됩니다. 다른 폴더에서 실행하거나 EXE만 옮겨도
같은 빌드를 검사합니다. 별도 프로파일은 `--profile <JSON 경로>`로 지정하며,
지정한 파일이 없거나 잘못되면 종료 코드 4로 중단합니다.

현재 실행 중인 카카오톡에 실제 적용·복원이 되는지 확인하려면 저장소에서 다음을 실행합니다.
기본 실행은 읽기 전용이고, `-Apply`는 광고 숨김 후 복원까지 검사합니다.
`-KeepApplied`를 함께 주면 복원 검증 뒤 다시 숨겨 둡니다.

```powershell
cargo build -p qt6-app
.\scripts\live_apply_check.ps1 -Apply -KeepApplied
```

검증은 메인 창이 보이고 광고가 노출된 상태에서 실행합니다. 실행 중 창을 이동하거나
최소화하면 검증이 실패할 수 있습니다. 결과는 기본적으로
`evidence/private/live-apply-check.json`에 저장됩니다.
이 검증은 광고 HWND의 표시 상태와 메인 창 유지 여부를 확인합니다.
광고 통신 차단·빈 공간 제거·다른 배율 및 팝업 광고 지원을 뜻하지 않습니다.

#### 방법 1. 실시간 백그라운드 감시 및 광고 차단 실행
카카오톡 베타가 실행 중일 때, 백그라운드에서 실시간으로 감시하며 광고를 즉시 차단합니다 (종료 시 원래대로 복구):
```powershell
.\kakaotalk-qt6-adblocker.exe --watch --apply
```
*(실행 중 창에서 `Ctrl + C`를 누르면 숨겨졌던 광고가 깨끗하게 원상 복원되며 종료됩니다.)*

#### 방법 2. 윈도우 로그인 시 자동 시작 등록
PC를 켤 때마다 자동으로 실행되도록 등록할 수 있습니다:
```powershell
.\kakaotalk-qt6-adblocker.exe --register-startup
```
- 상태 확인: `.\kakaotalk-qt6-adblocker.exe --startup-status`
- 등록 해제: `.\kakaotalk-qt6-adblocker.exe --unregister-startup`

#### 방법 3. 즉시 1회성 차단 적용
상주하지 않고 현재 떠 있는 광고만 즉시 숨기려면:
```powershell
.\kakaotalk-qt6-adblocker.exe --apply
```

#### 방법 4. 숨겨진 광고 원래대로 복원하기
차단을 풀고 광고를 다시 나타나게 하려면:
```powershell
.\kakaotalk-qt6-adblocker.exe --restore-and-exit
```

---

## 📖 CLI 명령어 및 옵션 가이드

### 1. 진단 및 관찰 모드 (Read-Only, 변경 0건 보장)

| 명령어 | 설명 |
|---|---|
| `.\kakaotalk-qt6-adblocker.exe --self-check` | 현재 OS, 프로세스 실행 여부, 프로파일 로드 상태, 업데이트 채널 준비 상태 점검 |
| `.\kakaotalk-qt6-adblocker.exe --inspect` | 카카오톡 프로세스 PID, 실행 파일명, 빌드 검증 상태(해시 일치·서명 유효성), 프로파일 요약 출력 (경로 등 PII 미출력) |
| `.\kakaotalk-qt6-adblocker.exe --dump-tree` | 카카오톡의 전체 윈도우 트리 구조를 콘솔/JSON으로 덤프 (대화방 제목 기본 마스킹) |
| `.\kakaotalk-qt6-adblocker.exe --shadow` | **(기본 실행 모드)** 광고 판정 파이프라인만 가동하고 아무런 조작을 가하지 않는 안전 관찰 |

> **팁:** 위 명령어 뒤에 `--json`을 붙이면 다른 프로그램이나 스크립트에서 파싱하기 좋은 정형화된 JSON 포맷으로 출력됩니다.

### 2. 차단 및 복원 모드

| 명령어 | 설명 |
|---|---|
| `.\kakaotalk-qt6-adblocker.exe --apply` | 5중 신호로 검증된 하단 배너 HWND에 대해 단발성으로 `SW_HIDE` 적용 |
| `.\kakaotalk-qt6-adblocker.exe --watch --apply` | **[권장]** 이벤트 훅 기반으로 창 생성을 감지하여 광고가 뜨는 즉시 지속적으로 은닉 |
| `.\kakaotalk-qt6-adblocker.exe --restore-and-exit` | 숨긴 광고 창에 `SW_SHOWNA`를 전달하여 원복한 뒤 종료 (상주 `--watch` 실행 중에는 중복 실행 방지로 거부됨 — 먼저 watch를 종료하면 종료 시 자동 복원됨) |
| `.\kakaotalk-qt6-adblocker.exe --off` | 광고를 원래대로 복원 (복원 경로도 단일 인스턴스로 직렬화됨) |

### 3. 시작프로그램 및 자동 업데이트

| 명령어 | 설명 |
|---|---|
| `.\kakaotalk-qt6-adblocker.exe --register-startup` | Windows 레지스트리(Run 키)에 자동 시작 등록 |
| `.\kakaotalk-qt6-adblocker.exe --startup-status` | 자동 시작 등록 여부 조회 |
| `.\kakaotalk-qt6-adblocker.exe --unregister-startup` | 자동 시작 등록 해제 |
| `.\kakaotalk-qt6-adblocker.exe --check-update` | GitHub 릴리스 매니페스트 서명 검증 및 신규 버전 존재 확인 (다운로드 안 함) |
| `.\kakaotalk-qt6-adblocker.exe --update` | 신규 버전을 다운로드하고 `qt6-updater.exe` 헬퍼를 통해 원자적 교체 수행 |

### 4. 종료 코드 (Exit Codes)

스크립트나 자동화 도구에서 결과 판정에 활용할 수 있습니다:
- `0`: 성공 / 정상 종료
- `2`: 지원하지 않는 OS (Windows 64-bit 필수)
- `3`: 미검증 카카오톡 빌드 (해시 불일치·서명 무효 등 Fail-Closed)
- `4`: 스냅샷 관찰 또는 프로파일 로드 오류
- `5`: 저널 복원 실패
- `6`: 권한 부족 또는 카카오톡 미실행 (`KakaoTalkUI.exe not running`) / 중복 실행 방지 락

---

## 🏗️ 아키텍처 및 크레이트 구성

본 프로젝트는 의존성과 책임을 분리한 고도의 모듈형 Rust 워크스페이스 구조를 갖추고 있습니다.

```text
kakaotalk-qt-adblocker/
├── Cargo.toml                  # Cargo Workspace 매니페스트
├── profiles/
│   ├── schema.json             # 프로파일 JSON 스키마
│   └── beta-26.9.2.447.json    # 검증된 Qt6 베타 레이아웃 프로파일
├── crates/
│   ├── qt6-core/               # 순수 판정 로직 및 데이터 모델 (I/O 및 Win32 의존성 완전 배제)
│   ├── qt6-win32/              # Win32 창 열거, 윈도우 스냅샷 수집, SetWinEventHook, 안전 API
│   ├── qt6-engine/             # 타깃 서명/해시 검증, MutationSafetyGate, 복원 저널(RestoreJournal)
│   ├── qt6-app/                # CLI 인자 파싱, 섀도우 모드 실행, 상주 루프, 업데이트 클라이언트
│   └── qt6-updater/            # ed25519 서명 검증 기반 원자적 셀프 업데이트 헬퍼 프로세스
└── scripts/                    # 품질 검사 및 실측 검증 스크립트
```

- **`qt6-core`**: OS나 네트워크 호출이 일체 없는 순수 Rust 상태/신호 엔진입니다. 독립적인 오라클 테스트 케이스 12종을 통해 정밀하게 검증됩니다.
- **`qt6-win32`**: `WinSta0\default` 데스크톱 바인딩, 프로세스 식별, 안전한 `SW_HIDE`/`SW_SHOWNA` 래퍼 및 모의 테스트용 추상화를 제공합니다.
- **`qt6-engine`**: 엄격한 안전 불변조건(I01~I16)을 강제하는 안전 게이트와 복원 저널을 총괄합니다.
- **`qt6-updater`**: 본체 실행 파일과 독립된 헬퍼로, 실행 중인 바이너리를 안전하게 백업 및 교체하고 실패 시 롤백합니다.

---

## 🛠️ 개발 및 빌드 방법

### 사전 요구 사항
- **OS:** Windows 10 또는 Windows 11 (64-bit)
- **개발 환경:** Rust 1.88 이상 (2021 Edition)

### 1. 릴리스 빌드
```powershell
cargo build --release
```
빌드가 완료되면 다음 산출물이 생성됩니다:
- `target/release/kakaotalk-qt6-adblocker.exe` (메인 CLI 실행 파일)
- `target/release/qt6-updater.exe` (업데이트 헬퍼 실행 파일)

> [!NOTE]
> `qt6-updater.exe`는 반드시 `kakaotalk-qt6-adblocker.exe`와 같은 디렉터리에 위치해야 자체 업데이트 기능이 정상 작동합니다.

### 2. 품질 검사 및 테스트

프로젝트의 모든 테스트 및 무결성 검증을 통과해야 합니다:
```powershell
# 포맷팅 검사
cargo fmt --all -- --check

# Clippy 정적 분석 (경고를 오류로 처리)
cargo clippy --workspace --all-targets -- -D warnings

# 워크스페이스 단위 테스트 및 오라클 계약 테스트 수행
cargo test --workspace
```

또는 제공되는 PowerShell 스크립트를 사용하여 한 번에 수행할 수 있습니다:
```powershell
# 개발 품질 게이트 일괄 검증
.\scripts\dev_check.ps1

# 읽기 전용 실측 파이프라인 스모크 테스트 (카카오톡 미실행 상태에서도 통과)
.\scripts\smoke_check.ps1
```

---

## 🛡️ 안전 불변조건 (Safety Invariants)

본 프로젝트는 사용자의 시스템 및 메인 카카오톡의 안정성을 위해 16가지 안전 불변조건을 엄격히 준수합니다:

| 식별자 | 명칭 | 보장 내용 |
|---|---|---|
| **I01** | `DefaultReadOnly` | 기본 실행은 변경이 0건인 `--shadow` 모드로 동작 |
| **I02** | `UnknownBuildNoTouch` | SHA-256 해시 핀 + Authenticode 서명 유효성(OS 신뢰 체인)이 확인되지 않은 바이너리는 절대 무조작 |
| **I03** | `ProcessBoundary` | 오직 검증된 `KakaoTalkUI.exe` PID 하위 윈도우만 대상으로 한정 |
| **I04** | `NormalViewNoTouch` | 메인 카카오톡 창, 대화창 등 소유자 없는 메인 윈도우는 은닉 원천 불가 |
| **I05** | `UiaOnlyNoTouch` | 독립 HWND가 없는 UIA 단독 요소는 일체 조작 금지 |
| **I06** | `IncompleteNoTouch` | 스냅샷 관찰이 불완전하거나 타임아웃된 경우 조작 배제 |
| **I07** | `WeakSignalNoTouch` | 단순 좌표나 클래스명이 아닌 5중 복합 신호가 모두 충족되어야 은닉 |
| **I08** | `MutationOwnership` | 당사 프로세스가 직접 숨긴 창만 저널에 기록하여 정확히 복원 |
| **I09** | `HandleReuseFence` | HWND 재사용 오작동 방지를 위한 프로세스 시작 시각 및 관계 재검증 |
| **I10** | `VersionDriftOff` | 카카오톡 업데이트 또는 프로세스 재시작 감지 시 안전 모드 전환 (일시적 검증 실패는 연속 3회 성공 시 자동 해제) |
| **I15** | `ConflictingMutator` | 경쟁 차단기나 중복 인스턴스 실행 시 충돌 방지를 위해 즉시 중단 |
| **I16** | `RespawnCircuitBreaker` | 광고가 비정상적으로 연속 재생성될 경우 차단기를 개방하여 무한 루프 방지 |

---

## ⚠️ 한계 및 기술적 유의사항 (투명한 안내)

1. **지원 지면의 범위 (`SUPPORTED_SPOT`)**
   - 현재 안정적으로 은닉이 가능한 영역은 **하단 포커스보드 배너 (Bottom Banner)** 입니다.
   - 플로팅 리치팝(Rich Popup) 광고는 관찰 전용(`DETECTION_ONLY`) 상태이며, 충분한 샘플 확보 및 안전 검증 전까지 조작하지 않습니다.
   - Qt Quick 렌더링 특성상 메인뷰 내부 영역의 픽셀 리사이징은 메모리 변조 없이는 불가능하므로 **원천 배제(`UNSUPPORTED`)**하고 있습니다.
2. **복원 저널의 생명주기**
   - 차단기가 비정상적으로 강제 종료(예: 작업 관리자 강제 종료)되는 경우 숨겨졌던 창 정보가 남을 수 있습니다.
   - 이 경우 카카오톡을 재시작하면 광고 창이 정상적으로 다시 생성됩니다.
   - 소유 프로세스가 종료된 저널 항목은 다음 복원 시 자동 정리됩니다.
3. **셀프 업데이트 부트스트랩**
   - v0.1.0 릴리스 바이너리에는 업데이트 준비 신호가 없어 `--update`가 항상 롤백됩니다.
     해당 버전을 사용 중이면 수정판 바이너리로 한 번 직접 교체(수동 설치)해야 이후 자동 업데이트가 동작합니다.

---

## 📄 라이선스

본 프로젝트는 [MIT License](LICENSE)에 따라 자유롭게 사용, 수정, 배포할 수 있습니다.
자세한 출처 및 이식 정보는 [docs/PROVENANCE.md](docs/PROVENANCE.md)를 참조하십시오.
