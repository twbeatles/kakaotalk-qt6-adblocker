# KakaoTalk Qt6 분석 환경 인벤토리 (ENVIRONMENT.md)

> **문서 버전:** 1.1 / 2026-10-29 KST
> **조사 대상:** Windows 11 호스트 상의 KakaoTalk Beta (Qt6 버전) 및 레거시 프로세스
> **조사 방식:** REA 정적 분석 + Win32 세션/데스크톱 런타임 실측
> **개인정보 처리:** 사용자 계정명·로컬 절대 경로는 기록하지 않는다.
> 아래 PID·HWND·좌표는 단일 세션의 예시이며 세션별로 달라진다.
> 재현 핀(버전·해시·서명 지문)은 공개 바이너리 식별용으로 유지한다.

---

## 1. 호스트 OS 및 하드웨어 환경

- **OS 버전:** Windows 11 Pro 64-bit (Build 26100)
- **아키텍처:** x86_64 (AMD64)
- **대화형 세션:** 대화형 Windows 세션 (예: `Session 1`)
- **창 스테이션 / 데스크톱:** `WinSta0\default` (에이전트 실행 환경은 별도 샌드박스 데스크톱에 격리되어 있어, 실측 시 `WinSta0\default`로 스레드 데스크톱 전환 수행)
- **화면 배율 / DPI:** 100% / 96 DPI (기본 좌표계 기준)

---

## 2. 카카오톡 설치 및 실행 바이너리 인벤토리

### 2.1 Qt6 베타 실행 파일 (`KakaoTalkUI.exe`)
- **전체 경로:** `%LOCALAPPDATA%\Programs\Kakao\KakaoTalk\bin\KakaoTalkUI.exe`
- **파일 크기:** 50,736,232 바이트 (~48.4 MB)
- **파일 버전 (FileVersion):** `26.9.2.447`
- **제품 버전 (ProductVersion):** `26.9.2.447`
- **회사명 (CompanyName):** `Kakao Corp.`
- **파일 설명 (FileDescription):** `KakaoTalk`
- **SHA-256 해시:** `3D9DC1F71D93920E872FBE4F4A0DB0028A9C8FF489C06F1F0EB837A83BB317C9`
- **PE 포맷:** PE32+ (x86_64, Machine: 0x8664 / 34404)
- **디지털 서명 상태:** `Valid`
  - **발행 대상 (Subject):** `CN=Kakao Corp., O=Kakao Corp., L=Jeju-si, S=Jeju-do, C=KR`
  - **인증 기관 (Issuer):** `DigiCert Trusted G4 Code Signing RSA4096 SHA384 2021 CA1`
  - **지문 (Thumbprint):** `78957C119943F858427D3819A212A73CCA068923`

### 2.2 설치 인스톨러 (`KakaoTalk_Setup.exe`)
- **보관:** 별도 보관 (저장소·릴리스 미포함, git 추적 제외)
- **파일 버전:** `26.9.2.447`
- **SHA-256 해시:** `71631EB3F7C0BD4AECCE81AE88FE6AD68A80550523C4DE8AF57594C4F79B5747`
- **PE 포맷:** PE32 (x86 32-bit 부트스트랩 인스톨러)
- **디지털 서명:** `Valid` (동일한 Kakao Corp. DigiCert 인증서)

---

## 3. 실행 중인 프로세스 트리 및 로드 모듈

### 3.1 프로세스 관계 (예시, 세션별 변동)
```text
explorer.exe (PID <예시>)
 └─ KakaoTalkUI.exe (PID <예시>) — [Qt6 메인 프로세스]
     └─ msedgewebview2.exe (PID <예시>) — [WebView2 렌더러 / AdFit 광고 호스팅]
```

### 3.2 주요 로드 모듈 (총 266개 모듈 중 카카오/Qt/웹뷰 관련 핵심 70개)
| 모듈명 | 크기 | 용도 및 위치 |
|---|---|---|
| `Qt6Core.dll` | 9.8 MB | Qt6 코어 라이브러리 (`bin\`) |
| `Qt6Gui.dll` | 8.8 MB | Qt6 GUI 및 렌더링 파이프라인 (`bin\`) |
| `Qt6Widgets.dll` | 6.1 MB | Qt6 위젯 프레임워크 (`bin\`) |
| `Qt6Qml.dll` | 5.0 MB | QML 엔진 (`bin\`) |
| `Qt6Quick.dll` | 4.8 MB | QtQuick 그래픽/UI 프레임워크 (`bin\`) |
| `Qt6Network.dll` | 5.7 MB | Qt 네트워크 계층 (`bin\`) |
| `EmbeddedBrowserWebView.dll` | 9.3 MB | Microsoft Edge WebView2 런타임 (`EBWebView\x64\`) |
| `qwindows.dll` | 970 KB | Qt 플랫폼 추상화(QPA) Windows 플러그인 (`plugins\platforms\`) |
| `mimalloc.dll` | 188 KB | 마이크로소프트 메모리 할당자 (`bin\`) |
| `Vox.dll`, `Vox3.dll` | ~49 MB | 카카오톡 음성/미디어 코덱 엔진 (`bin\`) |

---

## 4. 환경 식별 키 (Target Identity Key)

런타임 시 차단 도구가 타깃을 안전하게 식별하기 위한 튜플:
```rust
TargetIdentity {
    canonical_exe: "%LOCALAPPDATA%\\Programs\\Kakao\\KakaoTalk\\bin\\KakaoTalkUI.exe",
    sha256: [0x3D, 0x9D, 0xC1, 0xF7, ..., 0xC9],
    product_version: "26.9.2.447",
    signer_thumbprint: "78957C119943F858427D3819A212A73CCA068923",
    process_name: "KakaoTalkUI.exe",
}
```
이 키와 일치하지 않는 임의의 프로세스(모방 바이너리, 서명 미검증 빌드 등)는 무조건 `UNVERIFIED`로 처리되어 변경을 가하지 않습니다.
