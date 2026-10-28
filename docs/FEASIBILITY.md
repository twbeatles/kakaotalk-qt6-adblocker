# KakaoTalk Qt6 광고 차단 기술적 실행 가능성 평가서 (FEASIBILITY.md)

> 이 문서는 기존 무주입 HWND 방식의 평가 기록이다. 후속 사용자 승인 및 실기 검증으로
> 내부 Qt Loader 변경에 의한 목록 확장을 구현했고 새 기본 실행에 연결했다.
> 현재 동작과 범위는 [레이아웃 조사](REFLOW_INVESTIGATION_2026-10-28.md)를 참조한다.

> **문서 버전:** 1.0 / 2026-10-28 KST  
> **평가 결과:** **하단 포커스보드 배너 (Bottom Banner): `FEASIBLE (적용 가능)`**  
> **리치팝 (Rich Popup): `DETECTION_ONLY (추후 관찰 필요)`**  
> **메인뷰 내부 리사이징: `UNSUPPORTED (원천 배제)`**  

---

## 1. 광고 지면별 구조 판정 및 실증

### 1.1 하단 포커스보드 배너 (Bottom Banner)
- **분류:** **시나리오 A (독립 Top-level Owned HWND)**
- **식별 증거:**
  1. `KakaoTalkUI.exe` 프로세스에 속한 `Qt6103QWindowIcon` 클래스의 최상위 윈도우.
  2. `GW_OWNER`가 메인 카카오톡 윈도우(`Title='카카오톡'`, `Qt6103QWindowIcon`)로 지정됨.
  3. 윈도우 확장 스타일에 `WS_EX_NOACTIVATE` (0x08000000) 포함.
  4. 하위 자식 창 트리에 `Chrome_WidgetWin_1` (Title: `'AdFit NAS Advertisement'`) 존재.
  5. 기하학적 위치가 메인 창의 클라이언트 영역 하단 고정 높이 125px와 정확히 일치.
- **조작 실증 결과:**
  - `ShowWindow(hwnd, SW_HIDE)` 호출 시 광고 창이 완전히 숨겨짐.
  - 카카오톡 메인 UI는 정상적으로 반응하며 크래시나 기능 장애가 발생하지 않음.
  - `ShowWindow(hwnd, SW_SHOWNA)` 호출 시 즉시 100% 원래 상태로 무결하게 복원됨.
  - 복원율: **100% (검증 완료)**.

### 1.2 리치팝 광고 (Rich Popup)
- **분류:** **미관측 (`NOT_OBSERVED`)**
- **상태:** 현재 로그인 및 실행 세션 중 팝업 광고가 발생하지 않음.
- **방침:** 발생 시 별도의 독립 팝업 HWND 또는 UIA 요소인지 모니터링하며, 사전에 검증되지 않은 창은 절대 조작하지 않음 (`DETECTION_ONLY`).

### 1.3 메인 윈도우 내부 화면 재배치
- **분류:** **시나리오 D (단일 Qt Quick 렌더 표면)**
- **방침:**
  - 메인 윈도우 내부에는 Win32 자식 컨트롤이 존재하지 않으므로, Win32 API를 통한 리사이징 시도는 불가능.
  - 임의의 오버레이 윈도우를 씌우거나 QML 내부 메모리 패치를 시도하는 것은 절대 금지 (`UNSUPPORTED`).

---

## 2. 안전 불변조건 (Safety Invariants) 충족도 검증

| ID | 안전 불변조건 명칭 | 설계 반영 및 검증 내용 | 판정 |
|---|---|---|---|
| **I01** | `DefaultReadOnly` | 기본 실행 모드는 `--shadow` (관찰 및 JSON 출력만, mutation 0건) | `PASS` |
| **I02** | `UnknownBuildNoTouch` | SHA-256 및 디지털 서명 미검증 바이너리는 일체 무조작 | `PASS` |
| **I03** | `ProcessBoundary` | 검증된 `KakaoTalkUI.exe` PID 외 타 프로세스 일체 배제 | `PASS` |
| **I04** | `NormalViewNoTouch` | `GW_OWNER`가 0이거나 제목이 '카카오톡'인 메인 윈도우는 은닉 절대 불가 가드 적용 | `PASS` |
| **I05** | `UiaOnlyNoTouch` | 독립 HWND가 없는 UIA 단독 요소는 mutation 0건 보장 | `PASS` |
| **I06** | `IncompleteNoTouch` | 창 소유자나 클래스 조회가 불완전/타임아웃일 경우 무조작 | `PASS` |
| **I07** | `WeakSignalNoTouch` | 단순 좌표나 클래스명만으로는 부족, `GW_OWNER` + `AdFit` 자식 증거 복합 요구 | `PASS` |
| **I08** | `MutationOwnership` | 당사 프로세스가 실제로 숨긴 창만 복원 저널에 기록하여 복원 | `PASS` |
| **I09** | `HandleReuseFence` | HWND 재사용 방지를 위해 PID 생성 시각 및 부모/소유 관계 재검증 | `PASS` |
| **I10** | `VersionDriftOff` | 프로세스 재시작 또는 업데이트 감지 시 즉시 상태 초기화 | `PASS` |

---

## 3. 종합 Go/No-Go 판정

### **판정: GO (하단 배너 대상 외부 무손상 은닉 구현 착수 승인)**

1. **기술적 실현성:** Qt6 카카오톡의 하단 광고 배너는 메인 윈도우가 소유한 독립 Top-Level Owned HWND로 격리되어 있어, 인프로세스 DLL 인젝션이나 메모리 패치 없이 **순수 외부 Win32 `SW_HIDE`만으로 안전하게 광고를 제거**할 수 있습니다.
2. **복원 가능성:** 앱 종료 시 또는 `--restore-and-exit` 시 `SW_SHOWNA`를 호출하여 100% 원래 상태로 되돌릴 수 있습니다.
3. **오탐 방지 보장:** 메인 창, 대화방, 프로필 등 정상 UI는 `Owner == 0x0`이거나 별도 타이틀을 가지며, `AdFit NAS Advertisement` 자식 창을 가지지 않으므로 완벽하게 오탐을 격리할 수 있습니다.
