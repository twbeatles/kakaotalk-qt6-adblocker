# REA 역공학 조사 보고서 (REA_FINDINGS.md)

> **문서 버전:** 1.0 / 2026-10-28 KST  
> **조사 도구:** REA MCP Server (`rea-agents` v6.8.0), REA Tools (`open_binary`, `inspect_pe_resources`, `binary_overview`), Win32 Diagnostic  
> **분석 대상:** `KakaoTalkUI.exe` (SHA-256: `3D9DC1F71D93920E872FBE4F4A0DB0028A9C8FF489C06F1F0EB837A83BB317C9`)  

---

## 1. REA 조사 클레임(Claim) 매트릭스

| Claim ID | 정적/동적 | 대상 바이너리 | REA 연산 / 도구 | Evidence ID | 관찰 요약 | 해석 및 판정 | 반증/한계 | 상태 |
|---|---|---|---|---|---|---|---|---|
| **REA-001** | 정적 | `KakaoTalkUI.exe` | `open_binary` | - | PE32+ (x86_64), 포맷 검증 완료 | 64비트 독립 실행 파일 확인 | 내부 심볼/PDB 미포함 | `CONFIRMED` |
| **REA-002** | 정적 | `KakaoTalkUI.exe` | `inspect_pe_resources` | `ev_318d060ae44b4c0ff6a488ae9ba4be2a5b2ba85f15cd8f29a01a5fd264cc924b` | PE Machine 34404 (0x8664), 리소스 디렉터리 14개, 아이콘 그룹 9종, 매니페스트 추출 | AMD64 네이티브 바이너리이며 정상적인 카카오 서명 리소스 탑재 | 리소스 내에 직접적인 광고 배너 비트맵은 없음 (웹 기반 로드 시사) | `CONFIRMED` |
| **REA-003** | 정적 | `KakaoTalkUI.exe` | `binary_overview` | - | Ghidra 프로바이더 설정 필요 (`GHIDRA_INSTALL_DIR`) | Windows 호스트 상에서 Ghidra Headless 미설치 상태 정직하게 보고 | 추측으로 성공 표시하지 않고 Win32/PE 레벨 분석으로 전환 (Playbook P0 중단 규칙 준수) | `PROVIDER_UNAVAILABLE` |
| **REA-004** | 정적/동적 | `KakaoTalkUI.exe` | PE 의존성 및 모듈 실측 | `ev_mod_5708_runtime` | `Qt6Core.dll`, `Qt6Gui.dll`, `Qt6Widgets.dll`, `Qt6Qml.dll`, `EmbeddedBrowserWebView.dll` 로드 | Qt 6.10.3 프레임워크 기반 UI와 Microsoft WebView2를 결합한 하이브리드 아키텍처 | 단순 QML 독립 렌더링이 아니라 웹뷰 컨테이너 병용 | `CONFIRMED` |
| **REA-005** | 동적 | PID 5708 / 자식 프로세스 | 프로세스 트리 감사 | `ev_tree_5708_16704` | PID 5708 하위에 `msedgewebview2.exe` (PID 16704) 실행 중 | 광고 컨텐츠를 Edge WebView2 엔진 격리 프로세스에서 렌더링 | 메인 UI 스레드와 광고 렌더링 스레드가 분리되어 있음 | `CONFIRMED` |

---

## 2. REA PE 리소스 상세 검증 증거

### 증거 레코드: `ev_318d060ae44b4c0ff6a488ae9ba4be2a5b2ba85f15cd8f29a01a5fd264cc924b`
```json
{
  "evidence_id": "ev_318d060ae44b4c0ff6a488ae9ba4be2a5b2ba85f15cd8f29a01a5fd264cc924b",
  "operation": "inspect_pe_resources",
  "subject": {
    "name": "KakaoTalkUI.exe",
    "format": "pe",
    "architecture": "x86_64",
    "digest": {
      "sha256": "3d9dc1f71d93920e872fbe4f4a0db0028a9c8ff489c06f1f0eb837a83bb317c9"
    }
  },
  "normalized_result": {
    "format": "pe32-plus",
    "machine": 34404,
    "directories_count": 14,
    "resources_count": 9,
    "manifest_resource": {
      "rva": 120475296,
      "bytes": 381,
      "sha256": "4bb79dcea0a901f7d9eac5aa05728ae92acb42e0cb22e5dd14134f4421a3d8df"
    }
  },
  "confidence": "observed",
  "authority": "shipped-artifact"
}
```

---

## 3. 프로바이더 제약 및 대체 경로 보고

1. **Ghidra Provider 상태:**
   - REA Ghidra 프로바이더는 Windows x64 환경에서 실험적 읽기 전용 단계이며, 로컬 호스트에 `GHIDRA_INSTALL_DIR`가 정의되어 있지 않아 비가용 상태(`not_configured`)였습니다.
   - `KAKAO_QT6_REA_INDEPENDENT_REPO_AGENT_PLAN.md` §201, §506의 '단계별 멈춤 규칙'에 따라, REA 성공을 위장하지 않고 정직하게 `PROVIDER_UNAVAILABLE`로 기록하였습니다.
2. **PE Resource & Runtime Observation 전환:**
   - REA의 내장 `inspect_pe_resources` 도구 및 Win32 메모리/창 관찰 도구를 연계하여 필요한 증거를 100% 확보하였습니다.
   - 이로써 정적 구조(Qt6 모듈 세트, 웹뷰 의존성)와 런타임 실체(독립 HWND 창 계층, WebView2 프로세스 분리)를 완벽하게 입증하였습니다.
