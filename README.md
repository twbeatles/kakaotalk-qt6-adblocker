<div align="center">
  <img src="packaging/app_icon.png" width="128" height="128" alt="KakaoTalk Qt6 AdBlocker Logo" />
  <h1>KakaoTalk Qt6 AdBlocker</h1>
  <p><b>카카오톡 베타의 하단 광고 공간을 제거하고 채팅 목록을 확장하는 광고 차단기</b></p>
</div>

<div align="center">

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(64--bit)-0078D6?logo=windows)](https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases)
[![Target](https://img.shields.io/badge/KakaoTalk-Beta%20(Qt6)-yellow.svg)]()
[![Rust Native](https://img.shields.io/badge/Rust-Native-orange?logo=rust)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![No Admin Required](https://img.shields.io/badge/UAC-Not%20Required-brightgreen)](#-핵심-동작)

</div>

Windows PC용 **새로운 카카오톡 베타(Qt6 기반) 전용 광고 차단기**입니다.

**기본 실행은 광고 소재와 하단 흰 공간을 함께 제거합니다.** 창 크기를 유지하면서
채팅 목록이 아래까지 확장됩니다. 실행 파일의 이름·SHA-256·내장 서명 신뢰 체인과
광고 창의 소유·클래스·하단 기하학·AdFit 자식 관계를 확인한 뒤,
내장된 네이티브 실행기(약 0.3MB, C로 직접 작성)를 카카오톡 프로세스에 로드해
Qt 레이아웃 속성을 변경합니다.
설치된 카카오톡 EXE·DLL, `hosts`, DNS 및 네트워크 설정은 변경하지 않습니다.

일반 권한으로 실행하며, 별도 런타임(Python 등) 설치는 필요하지 않습니다.
내부 Qt 변경 없이 기존 광고 창 숨김만 사용하려면 `--no-reflow`,
아무것도 변경하지 않고 관찰하려면 `--shadow`를 사용합니다.

---

## ⚠️ 꼭 확인해주세요: 카카오톡 베타(Qt6) 전용 안내

> [!IMPORTANT]
> **본 프로그램은 새롭게 리뉴얼된 카카오톡 PC 베타 버전(`KakaoTalkUI.exe`) 전용입니다.**
>
> - **현재 검증 대상:** 카카오톡 PC 베타 **26.9.2.447 / Qt 6.10.3** (`KakaoTalkUI.exe`). 다른 빌드는 해시 검증에서 중단합니다.
> - **미지원 대상:** 기존 정식 버전 카카오톡 (프로세스 이름: `KakaoTalk.exe`, 구형 UI 기반)
>   *(※ 기존 정식 버전을 사용 중이시라면 [kakaotalk-layout-adblocker](https://github.com/twbeatles/kakaotalk-pc-adblock-py)를 이용해주세요.)*

### 💡 내가 쓰는 카카오톡이 베타 버전인지 확인하는 법 (1초 컷)
1. 카카오톡이 켜진 상태에서 키보드의 `Ctrl + Shift + Esc`를 눌러 **작업 관리자**를 엽니다.
2. 프로세스 목록에서 카카오톡을 찾았을 때 세부 이름이 **`KakaoTalkUI.exe`**로 되어 있다면 **베타 버전(Qt6)**입니다. (본 프로그램을 사용하시면 됩니다!)
3. 만약 이름이 `KakaoTalk.exe`라면 기존 정식 버전입니다.

---

## 📑 목차

1. [🚀 빠른 시작 (3단계 사용법)](#-빠른-시작-3단계-사용법)
2. [✨ 핵심 동작](#-핵심-동작)
3. [🖥️ 시스템 트레이 사용 가이드](#️-시스템-트레이-사용-가이드)
4. [⌨️ 편리한 활용 팁 및 CLI 옵션](#️-편리한-활용-팁-및-cli-옵션)
5. [❓ 자주 묻는 질문 (FAQ)](#-자주-묻는-질문-faq)
6. [🛠️ 개발 및 직접 빌드 가이드](#️-개발-및-직접-빌드-가이드)
7. [📜 라이선스](#-라이선스)

---

## 🚀 빠른 시작 (3단계 사용법)

복잡한 설치 과정 없이 다운로드 후 바로 사용할 수 있습니다.

이번 기본값 변경은 새 빌드에 적용됩니다. 기존 릴리스 배포와는 구분됩니다.

### 1단계: 압축 파일 다운로드
[GitHub Releases](https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases)에서 최신 버전의 ZIP 파일을 다운로드하고 원하는 폴더에 압축을 풉니다.
압축을 풀면 같은 폴더에 다음 파일들이 들어 있습니다:
- **`kakaotalk-qt6-adblocker.exe`** — 메인 광고 차단 프로그램
- **`qt6-updater.exe`** — 안전한 자동 업데이트 헬퍼

> 💡 **권장 설치 위치**: `C:\Tools\KakaoTalkAdBlocker\` 등 내 컴퓨터의 일반 로컬 폴더에 두는 것을 권장합니다.

### 2단계: 더블클릭하여 실행
`kakaotalk-qt6-adblocker.exe`를 **더블클릭**합니다.
- **관리자 권한을 묻는 번거로운 UAC 창이 전혀 뜨지 않습니다.**
- 검은색 콘솔 창 없이, 작업표시줄 오른쪽 아래(시계 옆 시스템 트레이)에 조용히 상주하며 실행됩니다.
- 하단 광고와 흰 공간을 제거하고 채팅 목록을 확장합니다. 카카오톡은 먼저 실행해 두세요.

### 3단계: 부팅 시 자동 시작 등록 (선택 사항)
컴퓨터를 켤 때마다 자동으로 켜지게 하려면, 명령 프롬프트(CMD)나 PowerShell에서 다음 명령어를 한 번만 입력하세요:
```powershell
.\kakaotalk-qt6-adblocker.exe --register-startup
```
*(등록 해제는 `.\kakaotalk-qt6-adblocker.exe --unregister-startup`)*

---

## ✨ 핵심 동작

- **하단 공간 제거가 기본값:** 광고 Loader를 레이아웃에서 제외해 목록이 남은 높이를 채웁니다.
- **검증된 빌드만 변경:** 실행 파일명·SHA-256·내장 서명 신뢰 체인·프로세스 시작시각을 확인하고,
  광고 창의 소유·클래스 패턴·제목·NOACTIVATE·하단 기하학·AdFit 자식을 프로파일 규칙으로 판정합니다.
  빌드 시점에는 QML 리소스와 타깃 EXE 해시를 고정합니다.
- **복원과 종료 연결:** 트레이의 복원·종료 또는 `--stop`으로 내부 변경을 복원하고 실행기를 해제합니다.
- **단독 EXE 실행:** 내부 실행기는 EXE에 포함되며 첫 실행 때 사용자 앱 데이터 폴더에 풉니다.
- **명시적 대안:** `--no-reflow`는 기존 Win32 창 숨김, `--shadow`는 변경 없는 관찰입니다.

실제 높이 변화, 복원 및 반증 기록은 [레이아웃 조사](docs/REFLOW_INVESTIGATION_2026-10-28.md)에 있습니다.
강제 종료와 정상 복원은 구분됩니다. 복원에 실패하면 카카오톡 재시작으로 원래 레이아웃을 다시 로드합니다.

---

## 🖥️ 시스템 트레이 사용 가이드

프로그램을 더블클릭해 실행하면 화면 오른쪽 아래(시계 옆 트레이 영역)에 아이콘이 나타납니다.
아이콘을 **마우스 우클릭**하면 직관적인 메뉴를 사용할 수 있습니다:

```text
┌───────────────────────────┐
│  상태 보기                 │ ← 현재 감시/차단 상태 알림 확인
│  지금 광고 적용            │ ← 현재 떠 있는 광고 즉시 숨기기
│  숨긴 창 복원              │ ← 숨겨진 광고를 원래대로 다시 표시
│  -----------------------  │
│  복원 후 종료              │ ← 광고를 원래대로 되돌려놓고 프로그램 종료
└───────────────────────────┘
```

- **상태 보기**: 현재 카카오톡 감시 및 광고 차단 상태를 윈도우 알림 배너로 보여줍니다.
- **지금 광고 적용**: 레이아웃 정리를 시작하거나 다시 시도합니다.
- **숨긴 창 복원**: 차단을 중지하고 레이아웃과 광고 창을 복원합니다.
- **복원 후 종료**: 차단했던 모든 광고 창을 원래 상태로 깨끗하게 복구한 뒤 프로그램을 안전하게 종료합니다.

---

## ⌨️ 편리한 활용 팁 및 CLI 옵션

터미널(PowerShell 또는 명령 프롬프트)을 선호하시거나 스크립트에 연동하고 싶으신 분들을 위한 옵션입니다.

### 💡 실사용 꿀팁

#### 1. 터미널에서 상태를 보면서 실행하고 싶을 때
```powershell
.\kakaotalk-qt6-adblocker.exe --watch --apply
```
*(터미널 창에서 감시 로그가 출력되며, `Ctrl + C`를 누르면 광고가 자동으로 원복되면서 종료됩니다.)*

#### 2. 원클릭 실행 배치 파일 만들기
메모장을 열고 아래 내용을 붙여넣은 뒤, 프로그램과 같은 폴더에 `카톡광고차단_실행.bat`으로 저장하면 더블클릭 한 번으로 손쉽게 트레이 상주 실행할 수 있습니다:
```bat
@echo off
chcp 65001 > nul
start "" "%~dp0kakaotalk-qt6-adblocker.exe" --tray
```

#### 3. 광고를 완전히 복원하고 종료하고 싶을 때
```powershell
.\kakaotalk-qt6-adblocker.exe --stop
```

### CLI 주요 명령어 요약

| 명령어 | 하는 일 |
| :--- | :--- |
| `.\kakaotalk-qt6-adblocker.exe` | **기본 실행:** 하단 공간 제거 및 목록 확장. 더블클릭하면 트레이 상주 |
| `.\kakaotalk-qt6-adblocker.exe --tray` | 백그라운드 트레이 모드로 실행 |
| `.\kakaotalk-qt6-adblocker.exe --watch --apply` | 콘솔 창에서 상태를 실시간 확인하며 상주 차단 (Ctrl+C 시 복원) |
| `.\kakaotalk-qt6-adblocker.exe --apply` | 현재 떠 있는 광고만 1회 즉시 차단 |
| `.\kakaotalk-qt6-adblocker.exe --no-reflow` | 내부 Qt 변경 없이 기존 광고 창 숨김만 상주 적용 |
| `.\kakaotalk-qt6-adblocker.exe --shadow` | 내부 실행기를 로드하지 않고 1회 관찰만 수행 |
| `.\kakaotalk-qt6-adblocker.exe --tray --shadow` | 변경 없는 트레이 관찰 모드 |
| `.\kakaotalk-qt6-adblocker.exe --stop` | 실행 중인 상주 차단기의 복원·종료 요청 |
| `.\kakaotalk-qt6-adblocker.exe --restore-and-exit` | 숨겼던 광고를 원래대로 복원하고 종료 |
| `.\kakaotalk-qt6-adblocker.exe --register-startup` | 윈도우 시작 시 자동 실행되도록 등록 |
| `.\kakaotalk-qt6-adblocker.exe --unregister-startup` | 시작프로그램 자동 실행 등록 해제 |
| `.\kakaotalk-qt6-adblocker.exe --startup-status` | 시작프로그램 등록 상태 확인 |
| `.\kakaotalk-qt6-adblocker.exe --self-check` | 현재 PC 환경 및 카카오톡 프로세스 준비 상태 점검 |
| `.\kakaotalk-qt6-adblocker.exe --check-update` | 최신 버전 업데이트가 있는지 확인 |
| `.\kakaotalk-qt6-adblocker.exe --update` | 최신 버전으로 자동 업데이트 적용 |
| `.\kakaotalk-qt6-adblocker.exe --inspect` | 타깃 버전·PID·서명 요약 출력 (민감정보 무기록) |
| `.\kakaotalk-qt6-adblocker.exe --dump-tree` | 창 트리를 JSON으로 덤프 (제목은 기본 마스킹) |
| `.\kakaotalk-qt6-adblocker.exe --off` | 숨긴 창을 복원 후 계속 실행(단발에서는 복원 후 종료) |
| `.\kakaotalk-qt6-adblocker.exe --json` | `--self-check`·`--dump-tree`·`--shadow` 결과를 JSON으로 출력 |
| `.\kakaotalk-qt6-adblocker.exe --profile <파일>` | 사용자 지정 프로파일 사용 (생략하면 내장 검증 프로파일) |
| `.\kakaotalk-qt6-adblocker.exe --redact` / `--no-redact` | 덤프·섀도우 제목 마스킹 켜기(기본값) / 끄기 |
| `.\kakaotalk-qt6-adblocker.exe --rounds N --interval-ms M` | `--shadow` 관찰 반복 횟수·간격 조절 |

### 종료 코드

스크립트·스케줄러 연동용입니다.

| 코드 | 의미 |
| :--- | :--- |
| 0 | 정상 |
| 2 | 지원 외 OS (Windows 전용 기능) |
| 3 | 미검증 빌드 (해시·서명·경로 불일치 — 변경 없이 종료) |
| 4 | 관찰 오류 (프로파일·업데이트 확인 실패 등) |
| 5 | 복원 실패 |
| 6 | 권한·타깃 검증 실패 (다른 인스턴스 실행 중·타깃 없음 등) |

---

## ❓ 자주 묻는 질문 (FAQ)

### Q1. 카카오톡 정식 버전에서는 왜 안 되나요?
> 카카오톡 정식 버전(`KakaoTalk.exe`)과 이번 새로운 베타 버전(`KakaoTalkUI.exe`)은 앱 내부 윈도우 구조와 프레임워크(Qt6)가 완전히 다릅니다. 정식 버전을 사용하고 계시다면 [기존 정식 버전용 차단기](https://github.com/twbeatles/kakaotalk-pc-adblock-py)를 이용해주세요.

### Q2. 광고가 다시 나타났어요!
> 현재 광고 Loader의 표시 상태는 주기적으로 다시 확인합니다. 메인 콘텐츠가 재생성되어 대상 Loader가 바뀌면 변경을 중단합니다. 트레이의 **[지금 광고 적용]**으로 다시 시도하거나 프로그램을 재실행하세요.

### Q3. 내부 코드 주입 없이도 사용할 수 있나요?
> `--no-reflow`로 실행하면 내부 Qt 실행기를 로드하지 않고 외부 Win32 API로 광고 창만 숨깁니다. 이 모드에서는 하단 흰 공간이 남습니다. 기본 공간 제거 모드는 내부 프로세스 주입을 사용합니다.

### Q4. 차단을 풀고 원래대로 되돌리고 싶어요.
> 트레이의 **[복원 후 종료]** 또는 `.\kakaotalk-qt6-adblocker.exe --stop`을 사용합니다. 이미 종료한 기존 창 숨김 작업은 `--restore-and-exit`으로 복원합니다. 상태가 남으면 카카오톡을 다시 실행하세요.

---

## 🛠️ 개발 및 직접 빌드 가이드

일반 사용자는 빌드할 필요 없이 Releases의 실행 파일을 받으시면 됩니다. 직접 소스코드를 빌드하고자 하는 개발자를 위한 안내입니다:

- **요구 사항:** Windows 10/11 (64-bit), Rust stable 최신 (2024 Edition, `rust-toolchain.toml`로 고정. rustup이 자동 적용)

```powershell
# 1. 네이티브 내부 실행기 빌드 (MSVC 필요, Python 불필요)
.\scripts\build_native_reflow.ps1

# 2. 내부 실행기를 포함한 릴리스 빌드
cargo build --release

# 산출물 확인
# target/release/kakaotalk-qt6-adblocker.exe
# target/release/qt6-updater.exe

# 3. 품질 및 단위 테스트 검증
cargo test --workspace

# 4. 개발 검증 스크립트 실행
.\scripts\dev_check.ps1
```

릴리스 갱신(다른 PC 포함)은 [docs/RELEASE.md](docs/RELEASE.md)를 참조하세요.

상세 아키텍처 및 기술 분석 내용은 [docs/ARCHITECTURE_AND_HANDOFF_PLAN.md](docs/ARCHITECTURE_AND_HANDOFF_PLAN.md) 및 [docs/FEASIBILITY.md](docs/FEASIBILITY.md)를 참고하세요.

---

## 📜 라이선스

본 프로젝트는 [MIT License](LICENSE)를 따릅니다.
출처 및 이식 내역에 대한 상세 정보는 [docs/PROVENANCE.md](docs/PROVENANCE.md)에서 확인하실 수 있습니다.
