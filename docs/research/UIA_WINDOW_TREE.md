# KakaoTalk Qt6 런타임 UI 및 창 계층 구조 (UIA_WINDOW_TREE.md)

> **문서 버전:** 1.0 / 2026-10-28 KST  
> **관찰 대상:** `KakaoTalkUI.exe` 실측 스냅샷 (PID·HWND·좌표는 단일 세션 예시, 세션별 변동)  
> **관찰 환경:** 데스크톱 `WinSta0\default`, 100% DPI  

---

## 1. 최상위 윈도우 및 소유(Owner) 계층 구조도

```text
[데스크톱 루트]
 ├─ HWND: 0x20C10 (메인 윈도우)
 │   ├─ 클래스명: Qt6103QWindowIcon (Qt 6.10.3)
 │   ├─ 윈도우 제목: '카카오톡'
 │   ├─ 소유자(Owner): 0x0 (None)
 │   ├─ 영역: [1269, 0, 1925, 1039] (크기: 656 x 1039, 클라이언트: 640 x 1030)
 │   ├─ 스타일: 0x96C70000 (WS_VISIBLE | WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | WS_THICKFRAME...)
 │   ├─ 확장 스타일: 0x00000100 (WS_EX_WINDOWEDGE)
 │   └─ Win32 자식 창: 0개 (순수 Qt Quick / QML 하드웨어 가속 다이렉트 렌더링)
 │
 └─ HWND: 0x30BE4 (하단 배너 광고 팝업)  <─── [핵심 타깃]
     ├─ 클래스명: Qt6103QWindowIcon (Qt 6.10.3)
     ├─ 윈도우 제목: 'KakaoTalkUI'
     ├─ 소유자(Owner): 0x20C10 (메인 윈도우에 속박된 Owned Popup)
     ├─ 영역: [1277, 906, 1917, 1031] (크기: 640 x 125, 클라이언트: 640 x 125)
     ├─ 스타일: 0x96000000 (WS_VISIBLE | WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN)
     ├─ 확장 스타일: 0x08000000 (WS_EX_NOACTIVATE ── 클릭해도 포커스를 뺏지 않음)
     │
     └─ [0x30BE4 내부 Win32 자식 창 계층]
         └─ HWND: 0x20C20 (Class: 'Qt6103QWindowIcon', Title: 'KakaoTalkUI') [640x125]
             └─ HWND: 0x150DC8 (Class: 'Chrome_WidgetWin_0') [640x125]
                 └─ HWND: 0x1600C0 (Class: 'Chrome_WidgetWin_1', Title: 'AdFit NAS Advertisement') [640x125]
                     ├─ HWND: 0x40C26 (Class: 'Chrome_RenderWidgetHostHWND', Title: 'Chrome Legacy Window')
                     └─ HWND: 0x20BF0 (Class: 'Intermediate D3D Window')
```

---

## 2. 세부 기하학(Geometry) 및 상대 위치 분석

| 속성 | 메인 윈도우 (`0x20C10`) | 광고 창 (`0x30BE4`) | 상대적 관계 |
|---|---|---|---|
| **Left** | 1269 | 1277 | Left 마진 = 8px (윈도우 경계선 두께) |
| **Top** | 0 | 906 | Top 거리 = 906px |
| **Right** | 1925 | 1917 | Right 마진 = 8px (우측 경계선) |
| **Bottom** | 1039 | 1031 | Bottom 마진 = 8px (하단 경계선) |
| **Width** | 656px | 640px | 광고 너비 = 메인 윈도우의 정확한 클라이언트 너비 (656 - 16 = 640) |
| **Height** | 1039px | 125px | 광고 높이 = 정확히 고정 125px 포커스보드 배너 |

### 기하학적 정밀 결론:
- 광고 창은 메인 윈도우의 Win32 자식 컨트롤(Child Control)이 아니라, 메인 윈도우(`0x20C10`)를 **Owner(소유자)**로 지정한 **Top-Level Owned Popup Window**입니다.
- 메인 윈도우가 이동/최소화/복원될 때, OS 윈도우 매니저와 카카오톡 UI 스레드가 이 Owned Window의 좌표를 메인 윈도우 클라이언트 하단 125px 영역(`[Left+8, Bottom-133, Right-8, Bottom-8]`)에 항상 추종 배치합니다.
- 광고 윈도우는 `WS_EX_NOACTIVATE` (0x08000000) 속성을 지니고 있어 사용자가 광고를 클릭해도 메인 창의 활성 상태가 유지되도록 설계되었습니다.

---

## 3. 내부 WebView2 컴포넌트 실측 분석

광고 창(`0x30BE4`) 내부의 자식 창 중 결정적인 증거:
- **`0x1600C0`**:
  - Class Name: `Chrome_WidgetWin_1`
  - Window Text: `AdFit NAS Advertisement`
- 이것은 카카오 자체 애드테크 플랫폼인 **AdFit (카카오 애드핏)** 광고를 마이크로소프트 Edge WebView2 컨트롤을 통해 동적으로 로드하고 있음을 100% 증명합니다.
- 기존 구버전 카카오톡의 `EVA_Window` / `EVA_ChildWindow` / `OnlineMainView` 구조는 완전히 폐기되었으며, Qt6 + WebView2 구조로 완전히 전환되었습니다.

---

## 4. 메인 윈도우 내부 구조 및 비파괴성 검증

- 메인 윈도우 `0x20C10`은 `EnumChildWindows` 결과 **자식 Win32 창이 0개**입니다.
- 즉, 친구 목록, 채팅방 목록, 탭 바, 검색창 등은 개별 HWND를 가진 Win32 컨트롤이 아니라, **단일 QQuickWindow 표면 상에 QML로 직접 그려지는 그래픽 요소**입니다.
- 따라서, **기존의 메인뷰 리사이징(`OnlineMainView`의 높이를 줄이고 자식 컨트롤을 조절하던 방식)은 Qt6에서 적용할 수 없으며 적용해서도 안 됩니다.**
- 오직 광고 전용 독립 창(`0x30BE4`)만을 타깃팅하여 처리해야 메인 카카오톡의 UI나 대화 기능에 일체의 파괴나 버그를 유발하지 않습니다.
