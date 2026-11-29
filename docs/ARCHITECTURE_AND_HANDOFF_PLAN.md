# KakaoTalk Qt6 광고 차단기 아키텍처 및 구현 핸드오프 지침서 (ARCHITECTURE_AND_HANDOFF_PLAN.md)

> **문서 버전:** 1.0 / 2026-10-28 KST  
> **대상 독자:** 후속 코딩 에이전트 (Codex, Claude Code 등) 및 Rust 엔지니어  
> **목적:** REA 역공학 및 실기 측정을 통해 규명된 Qt6 카카오톡 광고 구조를 바탕으로, 비파괴·외부 프로세스형 Rust 광고 관리 도구를 즉시 구현할 수 있도록 완전한 사양과 설계 청사진을 제공한다.

---

## 1. 시스템 아키텍처 개요

### 1.1 권장 크레이트 계층 구조 (Rust Workspace)
```text
kakaotalk-qt6-adblocker/
 ├─ Cargo.toml                  # Workspace 루트
 ├─ profiles/
 │   ├─ schema.json             # 프로파일 JSON 스키마
 │   └─ beta-26.9.2.447.json    # 검증된 Qt6 베타 프로파일
 ├─ tests/
 │   └─ oracle/                 # 독립 오라클 정답 정의 (픽스처는 각 크레이트 tests/ 내 인라인)
 ├─ crates/
 │   ├─ qt6-core/               # 순수 평가·신호 판정·데이터 모델 (No I/O)
 │   ├─ qt6-win32/              # Win32 창 열거, 스레드 데스크톱 전환, WinEventHook, 안전 API
 │   ├─ qt6-engine/             # 상태 머신 (관찰 → 판정 → 안전 게이트 → 적용 → 복원)
 │   ├─ qt6-app/                # CLI 인자 파싱, 로깅, 상주 감시, 복원 명령
 │   └─ qt6-updater/            # 셀프 업데이트 헬퍼 (원자 교체·백업·롤백)
```

### 1.2 모듈별 책임 경계
1. **`qt6-core` (Pure Core):**
   - Win32 API나 파일 시스템 호출이 전혀 없는 순수 Rust 라이브러리.
   - 창 그래프(`WindowGraph`), 노드 정보(`WindowNode`), 신호(`AdSignals`), 판정 결과(`Decision`) 정의.
   - 프로파일(`LayoutProfile`) 파싱 및 시그니처 매칭 로직.
2. **`qt6-win32` (OS 추상화):**
   - `WinSta0\default` 데스크톱 접근 및 윈도우 스냅샷 수집.
   - PID 스코프 기반 `SetWinEventHook` 설치 및 메시지 펌프 (`MsgWaitForMultipleObjects`).
   - `ShowWindow(SW_HIDE)` / `ShowWindow(SW_SHOWNA)` 래퍼.
   - 테스트용 `FakeWin32` 트레이트 및 모의 객체 제공.
3. **`qt6-engine` (오케스트레이션):**
   - 타깃 프로세스(`KakaoTalkUI.exe`) 탐색 및 서명/해시 검증.
   - 이벤트 수신 시 디바운스(Debounce, 200ms) 및 스냅샷 기반 재평가.
   - **`MutationSafetyGate`**: 소유자(Owner)가 없는 메인 창이나 정상 대화창의 은닉을 원천 차단.
   - **`RestoreJournal`**: 숨긴 창 목록을 메모리 저널로 유지하고 종료 시 원상 복원.
4. **`qt6-app` (엔트리포인트):**
   - CLI 명령어 제공 (`--inspect`, `--dump-tree`, `--shadow`, `--apply`, `--restore-and-exit`).
   - 기본 실행 모드는 레이아웃 확장 + 상주 감시 (bare 실행은 `watch`+`apply`로 자동 전환). `--shadow`는 변경 없는 관찰 전용 모드다.

---

## 2. 핵심 데이터 모델 및 판정 파이프라인

### 2.1 WindowNode 및 신호 구조체
```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowNode {
    pub hwnd: i64,
    pub pid: u32,
    pub class_name: String,
    pub title: String,
    pub visible: bool,
    pub rect: Rect,
    pub style: u32,
    pub ex_style: u32,
    pub owner: i64,
    pub parent: i64,
    pub children: Vec<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct AdSignals {
    pub is_owned_popup: bool,
    pub owner_is_main_kakao: bool,
    pub class_is_qt_window: bool,
    pub ex_style_has_noactivate: bool,
    pub has_adfit_child: bool,
    pub matches_bottom_geometry: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Ignore,
    ObserveOnly,
    ConfirmedAd(i64), // 은닉 대상 HWND
    Unsupported,
}
```

### 2.2 순수 판정 함수 (Pure Decision Logic)
```rust
pub fn evaluate_window(node: &WindowNode, main_window: Option<&WindowNode>) -> Decision {
    // 가드 1: 메인 윈도우 자체이거나 소유자가 없는 최상위 창은 절대 은닉 불가
    if node.owner == 0 || node.title == "카카오톡" {
        return Decision::Ignore;
    }

    let mut signals = AdSignals::default();
    signals.is_owned_popup = node.owner != 0;
    signals.class_is_qt_window = node.class_name.starts_with("Qt6") && node.class_name.ends_with("QWindowIcon");
    signals.ex_style_has_noactivate = (node.ex_style & 0x08000000) != 0;

    if let Some(main) = main_window {
        signals.owner_is_main_kakao = (node.owner == main.hwnd);
        // 메인 창의 클라이언트 하단 125px 부근에 위치하는지 검사
        let bottom_dist = (main.rect.bottom - node.rect.bottom).abs();
        let height = node.rect.bottom - node.rect.top;
        signals.matches_bottom_geometry = bottom_dist <= 16 && (height >= 110 && height <= 140);
    }

    // 강한 신호 조합: 메인 창이 소유 + Qt6 클래스 + WS_EX_NOACTIVATE + 하단 기하학 일치
    if signals.owner_is_main_kakao && signals.class_is_qt_window && signals.ex_style_has_noactivate && signals.matches_bottom_geometry {
        Decision::ConfirmedAd(node.hwnd)
    } else {
        Decision::Ignore
    }
}
```

---

## 3. 이벤트 기반 반응 루프 및 데스크톱 전환

### 3.1 WinSta0\default 스레드 데스크톱 바인딩
서비스나 샌드박스 세션에서 Win32 창을 열거할 때 빈 목록이 반환되는 문제를 방지하기 위해, 전담 워커 스레드 생성 시 `OpenDesktop("default")` 및 `SetThreadDesktop`을 필수로 적용해야 합니다.

```rust
// 전담 MTA 스레드에서 창 열거 및 훅 실행
std::thread::spawn(move || {
    unsafe {
        let desk = OpenDesktopW(w!("default"), 0, false, DESKTOP_ALL);
        if !desk.is_null() {
            SetThreadDesktop(desk);
        }
        // 창 열거 또는 WinEventHook 메시지 펌프 실행
    }
});
```

### 3.2 WinEventHook 설정
```rust
// KakaoTalkUI.exe PID에 한정하여 이벤트 구독
SetWinEventHook(
    EVENT_OBJECT_CREATE,
    EVENT_OBJECT_LOCATIONCHANGE,
    None,
    Some(hook_proc),
    target_pid,
    0,
    WINEVENT_OUTOFCONTEXT,
);
```

---

## 4. 프로파일 명세 (`profiles/beta-26.9.2.447.json`)

```json
{
  "schema_version": 1,
  "profile_id": "kakaotalk-qt6-beta-26.9.2.447",
  "channel": "beta",
  "binary": {
    "executable_name": "KakaoTalkUI.exe",
    "product_version": "26.9.2.447",
    "sha256": "3D9DC1F71D93920E872FBE4F4A0DB0028A9C8FF489C06F1F0EB837A83BB317C9",
    "signer_thumbprint": "78957C119943F858427D3819A212A73CCA068923",
    "trusted_signer": "Kakao Corp."
  },
  "rules": {
    "bottom_banner": {
      "strategy": "hide_owned_popup",
      "target_class_pattern": "^Qt6.*QWindowIcon$",
      "owner_class_pattern": "^Qt6.*QWindowIcon$",
      "owner_title": "카카오톡",
      "window_title": "KakaoTalkUI",
      "required_ex_style_mask": 134217728,
      "expected_height_range": [110, 140],
      "child_ad_token": "AdFit NAS Advertisement",
      "action": "ShowWindowHide"
    }
  },
  "allow_mutation": false
}
```

---

## 5. CLI 명령어 규격

| 명령 | 기능 설명 |
|---|---|
| `--self-check --json` | 환경, 데스크톱 바인딩, 타깃 프로세스 감지 상태 보고 |
| `--inspect` | 현재 실행 중인 카카오톡 버전, PID, 서명, 발견된 창 트리 요약 출력 |
| `--dump-tree --redact` | 전체 창 트리를 JSON 형식으로 덤프 (민감 텍스트 자동 마스킹) |
| `--shadow` | 관찰 전용 모드. 이벤트를 감시하고 차단 판정 결과만 로그/JSON으로 출력하며 실제 조작은 0건 |
| `--apply` | 사용자가 명시한 경우에만 검증된 독립 광고 HWND를 `SW_HIDE`로 은닉 |
| `--off` | 차단 동작을 끄고 현재 프로세스가 숨긴 모든 창을 `SW_SHOWNA`로 즉시 복원 |
| `--restore-and-exit` | 복원 저널에 기록된 모든 창을 원상 복원한 후 프로세스 정상 종료 |
| `--watch` | 상주 모드: 이벤트 기반 관찰/적용 루프 (Ctrl+C로 종료 시 복원) |
| `--tray` | 트레이 상주 감시 (콘솔 유무와 무관하게 상주, 메뉴로 제어) |
| `--stop` | 실행 중인 상주 감시기를 복원 후 종료 |
| `--check-update` / `--update` | 서명된 업데이트 확인 / 다운로드·스테이징 후 헬퍼에 인계하고 종료 |
| `--register-startup` / `--unregister-startup` / `--startup-status` | 로그인 자동 시작 등록 / 해제 / 실효 상태 확인. 등록 명령줄은 항상 `"<exe>" --tray`이며 차단 여부는 `qt6_settings.json`의 `blocking_enabled`(트레이 [차단 켜기/끄기]가 저장)를 따른다. `--register-startup --shadow`는 이 값을 꺼짐으로 기록한다 |

---

## 6. 후속 에이전트를 위한 단계별 구현 가이드

1. **Step 1: Workspace 및 크레이트 뼈대 생성**
   - 루트 `Cargo.toml`에 `qt6-core`, `qt6-win32`, `qt6-engine`, `qt6-app`, `qt6-updater` 등록.
   - Windows 의존성 크레이트: `windows = { version = "0.58", features = ["Win32_Foundation", "Win32_UI_WindowsAndMessaging"] }`, `crossbeam-channel = "0.5"`, `serde`, `serde_json`, `clap`.
2. **Step 2: `qt6-core` 구현 및 독립 오라클 테스트 작성**
   - `model.rs`, `signals.rs`, `evaluate.rs` 작성.
   - `tests/fixtures/`의 합성 픽스처(정상 대화창, 광고 배너, 모방 창 등 10종)에 대해 단위 테스트 통과 검증.
3. **Step 3: `qt6-win32` 데스크톱 스위처 및 창 스냅샷 구현**
   - MTA 스레드 기반 `WinSta0\default` 데스크톱 전환.
   - `EnumWindows` 및 `EnumChildWindows`를 통한 `WindowNode` 트리 빌더 작성.
   - `FakeWin32`를 구현하여 CI 환경에서도 Win32 API 없이 100% 모의 테스트 가능하도록 구성.
4. **Step 4: `qt6-engine` 상태 머신 및 복원 저널 구현**
   - `TargetVerifier`로 서명/해시 검증.
   - `RestoreJournal`로 `SW_HIDE` 적용 전 상태 기록 및 종료 시 복원 핸들러(`Ctrl+C` 트랩) 등록.
5. **Step 5: `qt6-app` CLI 통합 및 섀도우 모드 검증**
   - `--shadow` 모드로 실행하여 실제 카카오톡 배너 감지 이벤트가 실시간으로 로깅되는지 확인.
   - `--apply` 플래그 추가 시 광고 창이 안전하게 은닉되고 대화방/친구목록에 이상이 없는지 확인.

## 2026-11-18 카카오톡 자체 업데이트 대응

증상: 재부팅 직후 카카오톡이 26.9.2.447 → 26.10.0.492로 스스로 업데이트하고 재시작했다. 해시 핀(`binary.sha256`, `native/reflow/profile_pins.h`)이 깨져 상주 차단기가 로그 없이 관찰 모드로 빠졌다. 사용자에게는 "재부팅하면 차단이 안 된다"로만 보였다.

신뢰 모델 (`TargetVerifier::verify`):

- 실행 파일명 `KakaoTalkUI.exe` 일치 + Authenticode 내장 서명이 OS 신뢰 체인으로 유효해야 한다 (공통).
- 해시가 `binary.sha256`과 맞으면 신뢰한다 (기존 동작).
- 맞지 않으면 리프 인증서 서명자 표시 이름(`qt6_win32::embedded_signature_signer`)이 `binary.trusted_signer`(`Kakao Corp.`)와 정확히 같아야 한다. 이름은 검증을 통과한 같은 WinTrust 상태 핸들에서 읽는다.
- `trusted_signer`가 없는 프로파일은 이전처럼 해시 핀에만 의존한다.

헬퍼 핀 (프로토콜 `qt6-reflow/3`): 호스트가 검증 직후 실행 파일과 Qt DLL 4개(`Qt6Core/Gui/Qml/Quick`)를 해시해 `--pin-exe <hex> --pin-qt <core>,<gui>,<qml>,<quick>`로 넘긴다. 헬퍼는 주입 직전에 다시 해시해 대조하므로, 검증과 주입 사이에 파일이 바뀌면 변경 없이 거부한다. 두 인자가 없으면 빌드 핀(`profile_pins.h`, `scripts/experimental/reflow-profile.json`)을 쓴다. `scripts/live_reflow_check.ps1`처럼 인자 없이 실행하면 빌드 핀 기준이다. 핀은 헬퍼를 새로 띄울 때만 계산한다(유지 중에는 해시 비용 없음).

남는 안전 장치: 헬퍼는 Qt 공개 API 심볼을 이름으로 찾고, 없으면 `qt-init`에서 거부한다. QML 구조 검증(`mainWindowContent`·`content`·`bannerLoader`·`banner`가 각각 하나)과 지오메트리 검증도 그대로다. 업데이트로 QML 구조가 바뀌면 변경 없이 실패하고 백오프 뒤 한도에서 멈춘다.

가시성 보완:

- 타깃 재식별(`refresh_target_on_restart`)·드리프트 검사에서 미검증 빌드로 전환되면 `unverified build pid=… : observe only` 로그와 트레이 풍선, 툴팁 상태를 남긴다. 재식별마다 `target re-identified pid=… verified=…`를 남긴다.
- 로그인 자동 시작 직후 카카오톡은 창 없이 알림 영역에만 있다. 메인 창(소유자 없는 최상위 · 제목 `카카오톡` · `Qt6…QWindowIcon` · 보임)이 정확히 하나가 아니면 헬퍼를 띄우지 않고 기다린다. 실패로 세지 않으므로 백오프를 소진하지 않는다.
- 첫 지오메트리 검증 실패는 레이아웃이 자리 잡기 전의 일시적 실패인 경우가 많아 풍선을 띄우지 않는다. 연속 2회 실패와 한도 도달 때만 풍선을 띄운다. 그 뒤 재시도가 성공하면 "레이아웃 정리 완료 (재시도 성공)"를 알린다. 실패 로그는 매번 남긴다.

실기 확인 (2026-11-18, KakaoTalkUI 26.10.0.492, Kakao Corp. 서명 유효): `--inspect --json`이 `signer_trusted=true, verified=true`를 보고했다. 상주 `--tray`가 첫 시도의 일시적 지오메트리 실패 뒤 5초 재시도에서 `APPLIED_EXPERIMENT`, `geometry_verified=true`로 적용했다.

## 2026-11-03 안정성 보완

카카오톡 부재는 `pid=0`인 정상 세션 상태다. 별도의 blocking target wait 없이 공통 이벤트 루프에서 트레이 재설치·업데이트 결과·시작프로그램 메뉴·종료 요청을 처리한다. 대상이 나타나면 후크와 검증을 갱신한다. 업데이트 준비 신호는 세션 초기화 완료 후 보낸다. 이 신호는 대상 미실행/미검증 관찰도 허용하며 실제 광고 제거 성공을 뜻하지 않는다.

`AppSettings::update`는 별도 프로세스 간 settings mutex와 프로세스 내 mutex로 read-modify-write를 묶는다. 설정과 저널은 파일 sync 후 rename한다. 저장 실패는 트레이/로그 또는 CLI 종료 코드로 전달한다. 레거시 적용 후 저널 저장에 실패하면 즉시 복원을 시도하고 추가 적용을 중단한다.

레거시 복원 기록은 HWND에 붙인 인스턴스 표식을 포함한다. 같은 PID/start/class여도 창이 파괴되어 표식이 없어지면 복원하지 않는다. 구버전 저널은 읽을 수 있지만 표식 없는 항목에 강제 show를 하지 않는다.

## 2026-11-29 감사 후속 결정 (ISSUE-001·002, Gap 3건)

### D1 — 버전 무관 서명자 신뢰 유지, 검증기 동작 변경 없음

결정: `TargetVerifier::verify`에 버전 범위 게이트를 두지 않고, 버전 무관
신뢰를 공식 정책으로 유지한다. 호출자(`verify_current_build`)는 계속
`product_version: None`을 넘기고, 판정은 "파일명 + 유효 Authenticode 체인 +
(해시 핀 또는 서명자 `Kakao Corp.`)"로만 한다.

근거: 카카오톡이 로그인 직후 스스로 업데이트·재시작하는 일이 잦아(11-18
실측 26.9.2.447 → 26.10.0.492) 버전 게이트는 정상 사용자의 차단을 매번
멈춘다. 최종 안전망은 버전이 아니라 네이티브 QML 구조·기하 검증
(`reflow_test_gates` 8케이스: 정상 수용 2건 + 불완전·중복 Loader·외래
클래스·외래 부모·배너 소실·과폭 Loader 거부 6건)과 사후 측정에 둔다.
구조가 바뀌면 헬퍼가 변경 없이 거부하고 백오프 뒤 한도에서 멈춘다.

테스트 고정 (`crates/qt6-engine/tests/verifier.rs`): 신뢰 서명자 +
비핀 해시 + 버전 생략 → `Ok`, 명시 버전 불일치 → `Unverified`
(핀 일치 여부와 무관), `trusts_signer` 대소문자·양끝 공백 변형.
네이티브 `--test-gates`는 구조 변경 거부(소실·중복·외래)를 직접
커버하므로, QML 구조 변경 시나리오는 네이티브 레벨에서 거부됨이
보장된다.

### D2 — 업데이트 후 재실행은 상주가 있었을 때만

결정: `run_update`이 멈춘 상주 감시기 여부(`watcher_stopped`)를
`apply_update` → `prepare_update` → `StagedUpdate::relaunch`로 전달하고,
`launch_helper`는 `false`일 때 헬퍼에 `--no-relaunch`를 넘긴다
(`qt6-updater`의 기존 `no_relaunch` 플래그, 동작 변경 없음).

근거: 상주가 없던 상태의 콘솔 `--update`는 "업데이트만"을 원한
사용자를 뜻밖에 상주시킨다. 트레이 [업데이트 설치] 경로는 설치 시점에
상주가 실행 중이므로(`spawn_update_process` → 별도 `--update`
프로세스가 상주를 멈춤) `watcher_stopped=true` → 재실행 유지로
바뀌지 않는다.

### 그 외 문서화 (동작 변경 없음)

- 다중 실행: `KakaoTalkUI.exe`가 2개 이상이면 첫 PID만 감시한다
  (`begin.rs`: 로그 + `monitoring pid=` 안내). 모르는 인스턴스는
  건드리지 않는 fail-closed이며, 두 번째 인스턴스의 광고는 남는다.
- `APPDATA` 미설정 시 상대경로 fallback: `runtime_paths()`는
  `./AppData/Roaming/KakaoTalkQt6AdBlocker` 아래에 쓰므로, 콘솔 실행
  위치에 따라 작업 디렉터리 안에 파일이 생긴다 (절대경로 고정이
  아니라 문서화로 확정).
- `on_end_session` 4초 nudge는 best-effort다: 로그오프·종료 처리에서
  돌아오지 않으면 OS가 프로세스를 끝내므로, 복원 미확인 시 다음
  부팅에 "비정상 종료" 안내가 뜰 수 있다. `--stop`·`--off` 재확인
  또는 카카오톡 재시작으로 복구한다.
