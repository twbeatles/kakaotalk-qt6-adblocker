# 하단 흰 공간과 채팅 목록 확장 조사

## 사용자 목표 및 반증

목표는 메인 창 크기를 유지하면서 채팅 목록이 하단까지 채워지는 것이다.
기존 `SW_HIDE` 구현은 이 목표를 충족하지 않는다. 상주 `--watch --apply`로
광고 HWND와 자식들이 숨겨진 상태에서도 사용자가 흰 하단 공간을 확인했다.
따라서 기존 실기 보고서의 PASS를 전체 화면 정리 성공으로 해석하면 안 된다.

이후 사용자가 내부 Qt 진단·변경 실험을 명시적으로 승인했다. 별도 Frida 도구로
`bannerLoader`를 숨기자 메인 콘텐츠는 640×1030px로 유지되고 목록 영역이
904px에서 1030px로 늘어났다. 사용자는 흰 공간 제거와 목록 확장을 확인했다.
이 결과를 바탕으로, 사용자의 후속 요청에 따라 새 EXE의 기본 상주 모드에
레이아웃 정리를 연결했다. 새 빌드는 독립 실행기를 본체에 포함한다.
기존에 배포된 무주입 EXE와 구분하며, `--no-reflow`로 기존 방식을 선택할 수 있다.

## 수집 근거

- 대상: 실행 중인 `KakaoTalkUI.exe` 26.9.2.447.
- 원본 파일 SHA-256: `3D9DC1F71D93920E872FBE4F4A0DB0028A9C8FF489C06F1F0EB837A83BB317C9`.
- 메인 HWND 하위에서 별도 채팅 목록 HWND를 발견하지 못했다.
- 설치 폴더 `Qt6/qml/appUI/onlineMain/qmldir`는 내부 리소스
  `:/qt/qml/appUI/onlineMain/`를 우선 사용하도록 선언한다.
  이 모듈의 실제 `.qml` 파일은 설치 폴더에 없다.
- 디스크 EXE의 제한된 문자열·zlib·Zstandard 검색에서는 관련 QML을 찾지 못했다.
  PE에는 `.themida`, `.boot` 등의 섹션과 높은 엔트로피 영역이 관찰됐다.
- 실행 중인 EXE의 매핑 영역만 읽기 권한으로 수집한 뒤 내부 QML 리소스를 복원했다.
  힙·다른 프로세스·다른 모듈은 수집하지 않았고, 실행 파일과 메모리를 변경하지 않았다.
  덤프와 복원한 전체 QML은 Git에서 제외되는 `evidence/private/qml-layout/`에 둔다.
- 복원한 `MainWindowContent` 리소스의 SHA-256:
  `B4DD144755B7EC64BE41D54972568D0466EC5B446C7F60A574159286C6BFC423`.
- 화면 캡처 도구는 native pipe 연결 실패로 사용할 수 없었다.
  REA doctor는 네이티브 분석 엔진 부재를 보고했다. REA 디컴파일 결과로 주장하지 않는다.

## 원인

복원한 `MainWindowContent`의 `ColumnLayout`에는 높이를 채우는 `StackView`,
구분선, 그리고 `bannerLoader`가 차례로 배치된다. Loader는 광고 모델의
`isVisible`에 연결되어 있고 최대 높이는 100dp다. `AdBanner`는 별도로
100dp의 implicitHeight와 밝은 배경을 갖는다. 화면 배율이 적용된 실측 광고
창 높이는 125px였다.

`SW_HIDE`는 별도 WebView 팝업 HWND만 숨긴다. Qt 내부의 Loader와 배경,
레이아웃 점유 상태는 그대로이므로 흰 영역이 남는 현상을 설명한다.
`AdBannerPopupAnchor`의 표시 조건도 내부 아이템의 visible 상태를 참조한다.

## QML 소스 변경 후보

`bannerLoader`의 표시 바인딩 한 곳을 `visible: false`로 바꾸는 후보를 준비했다.
구분선도 Loader의 visible을 참조하므로 함께 사라지는 구조다. 높이를 채우는
StackView가 빈 공간을 받는 구조다. 후보 QML 파일 자체는 설치하지 않았고,
아래 런타임 도구로 동일 Loader의 native setter를 호출해 재배치를 실증했다.

```powershell
python scripts/prepare_qml_reflow.py --source evidence/private/qml-layout/zstd-4749a50.txt
```

이 명령은 입력 리소스의 해시를 검증하고 로컬 원본·후보·diff·manifest만 생성한다.
현재 카카오톡에 연결하지 않고 설치 파일을 쓰거나 프로세스에 주입하지 않는다.
검토 파일: `evidence/private/reflow-candidate/reflow.patch`.

실제 적용에는 내부 QML 객체의 속성을 바꿀 실행 경로가 추가로 필요하다.
기존 프로젝트의 무주입 외부 HWND API만으로는 이 속성에 접근하지 못한다.
이 후보 파일을 생성하는 것만으로 실행 중인 화면이 바뀌지는 않는다.

## 실험 도구 및 실제 결과

`scripts/experimental/qt_reflow_probe.py`와 `qt_reflow_agent.js`는 Frida를 주입하는
별도 도구다. 설치된 EXE·DLL·QML 파일은 변경하지 않는다. 실행 중 프로세스에는
진단 코드와 후크를 로드하고 `QQuickItem::setVisible(false)`를 호출한다.
무주입 보장은 새 기본 모드에 적용되지 않는다. 무주입 모드는 `--no-reflow`다.

- EXE와 Qt Core/Gui/Qml/Quick DLL 네 개의 정확한 SHA-256 핀을 검사한다.
  프로파일은 `scripts/experimental/reflow-profile.json`이다.
- 메인 창의 GUI 스레드가 메시지 처리를 마친 지점에서만 Qt API를 호출한다.
- QML id·클래스·ColumnLayout 부모 관계·광고 자식·너비와 높이를 함께 검증한다.
  채팅 텍스트나 모델 내용은 읽지 않는다.
- 원래 QML 바인딩을 제거하지 않는다. 해당 Loader의 visible setter만 변경한다.
  유지 모드에서는 정확한 Loader 포인터의 표시 쓰기를 감시하고, 250ms마다
  표시 상태를 재평가한다. 앱의 메시지 처리 상황에 따라 재평가는 지연될 수 있다.
- Loader 소멸을 감지하면 저장 포인터를 버린다. 새로운 객체에 자동으로 적용하지
  않으므로, 메인 콘텐츠가 재생성된 경우 중지 후 다시 실행해야 한다.
- 중복 적용은 OS 파일 잠금으로 거부한다. 종료 시 저장된 표시 상태를 복원하고
  세션을 해제한다. 강제 종료를 정상 복원 경로로 취급하지 않는다.

실기 결과:

| 검사 | 결과 |
|---|---|
| 메인 콘텐츠 크기 | 적용 전후 640×1030px 유지 |
| 채팅 목록 영역 높이 | 904 → 1030px |
| bannerLoader/AdBanner | visible 1 → 0 |
| 복원 | 목록 높이 904px, Loader visible 1로 복귀 |
| 사용자 화면 확인 | 흰 공간 제거 및 목록 확장 확인 |
| 표시 재요청 시험 | 다시 보이도록 한 쓰기 후 0.8초 뒤 확장 상태 복구 |
| 구조 반증 | 불완전 관찰·다른 클래스·다른 부모·중복 Loader·광고 누락 5종 거부 |
| 프로세스 반증 | 카카오톡이 아닌 PID는 attach 전에 거부 |
| QML 후보 반증 | 다른 소스 해시는 출력 파일 생성 전에 거부 |
| 중복 실행 | 두 번째 적용 거부 |
| 별도 중지 명령 | 백그라운드 적용 세션의 복원·종료 확인 |

구조와 높이 값은 실제 Qt API로 측정했고, 픽셀 단위 화면 자동 비교는 하지 않았다.
실행 근거는 로컬 `evidence/private/qt-reflow-*.json`과
[공개 요약](../evidence/public/reflow-2026-10-28.json)에 있다.

## 실행 및 중지

새 빌드의 기본 실행은 아래 Python 명령을 사용하지 않아도 레이아웃 정리를 켠다.
트레이의 복원·종료 또는 본체의 `--stop` 명령이 내부 실행기 복원과 연결된다.
이하 명령은 개발·진단용 독립 실행 경로다.

기본 EXE 실기 검증에서도 다음을 확인했다.

- 저장소 밖 임시 폴더에 EXE 하나만 복사하고, 인수 없이 실행: 목록 확장 PASS.
- Python DLL과 Frida 확장 모듈은 번들 추출 폴더에서 로드됨을 확인.
- 본체 `--stop`: 내부 실행기 복원 확인 후 정상 종료, 목록 높이 904px로 복귀.
- 본체 프로세스 강제 종료: 내부 실행기가 부모 종료를 감지해 Qt 상태 복원.
- 명시적 `--shadow --json`: 변경 0건, 내부 실행기의 상태 파일 변경 없음.
- fmt·Clippy 및 워크스페이스 테스트 77개 통과. 기본값·진단 우선순위도 테스트한다.

저장소 루트에서, 카카오톡 메인 창이 열린 상태로 실행한다.

```powershell
# 최초 한 번, 저장소 안의 별도 의존성 폴더에만 설치
python -m pip install --target target/reflow-probe-deps -r scripts/experimental/requirements.txt

# 구조 진단 (Frida 주입은 수행하며, Qt 표시 속성은 변경하지 않음)
python scripts/experimental/qt_reflow_probe.py

# 실제 공간 제거 및 유지 (Ctrl+C로 복원하고 종료)
python scripts/experimental/qt_reflow_probe.py --apply --hold

# 다른 터미널에서 유지 세션 중지 요청
python scripts/experimental/qt_reflow_probe.py --stop
```

PID와 메인 HWND는 자동 식별한다. 여러 타깃이나 메인 창이 있으면 중단하며,
필요한 경우 `--pid`와 `--hwnd`를 명시할 수 있다. 검증된 버전만 적용한다.
상태 파일은 `evidence/private/qt-reflow-state.json`이다.
도구를 강제 종료했거나 상태 복원에 실패한 경우 카카오톡 재시작으로 원래 QML을
다시 로드한다. 기존 HWND 차단기를 동시에 실행하는 상황은 검증하지 않았다.

## 남은 검증

스크롤·탭 변경·창 크기 조절·최소화 복귀·잠금 화면 전환·메인 콘텐츠 재생성·
장시간 유지 및 앱 자체 업데이트는 이번 검증에 포함하지 않았다. 다른 버전은
해시 핀으로 거부하며 자동 확장 지원으로 주장하지 않는다.

공식 API 참고: [Qt Quick Item](https://doc.qt.io/qt-6/qquickitem.html),
[Frida JavaScript API](https://frida.re/docs/javascript-api/),
[Qt 6.10.3 QArrayData](https://raw.githubusercontent.com/qt/qtbase/v6.10.3/src/corelib/tools/qarraydata.h),
[SetWindowRgn](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowrgn).
창 영역 자르기는 렌더 영역을 제한할 뿐 내부 채팅 목록을 확장하는 해결책이 아니다.
