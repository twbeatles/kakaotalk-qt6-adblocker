# 릴리스 패키징 안내

릴리스 ZIP 한 개에 아래 산출물을 함께 넣는다. 헬퍼 프로토콜이 맞지 않으면
`--update`가 거부되므로 두 바이너리는 항상 같은 릴리스에서 빌드한다.

```text
kakaotalk-qt6-adblocker-vX.Y.Z.zip
├─ kakaotalk-qt6-adblocker.exe   # CLI 본체
├─ qt6-updater.exe               # 셀프 업데이트 헬퍼 (같은 폴더 필수)
├─ profiles/
│  └─ beta-26.9.2.447.json      # 검증된 프로파일
└─ update.json                   # 서명 매니페스트 (릴리스 절차는 README 참조)
```

## 빌드 및 리소스

- `packaging/app_icon.ico`: 앱 및 트레이용 Windows 표준 멀티 레이어 아이콘 (16x16 ~ 256x256).
- `packaging/app_icon.png`: 고해상도 마스터 아이콘 (512x512).

`cargo build` 시 바이너리에 리소스로 자동 임베딩됩니다.

```powershell
.\scripts\build_reflow_helper.ps1 -InstallDependencies
cargo build --release -p qt6-app -p qt6-updater
```

기본 레이아웃 제거에 필요한 Frida/Python 실행기는 PyInstaller 단일 EXE로 만든 뒤
본체에 포함한다. 사용자의 Python 설치는 필요 없다. 빌드 시 실행기가 없으면
Windows 릴리스 빌드를 중단한다. `QT6_REFLOW_HELPER_PATH`로 다른 빌드 산출물을
명시할 수 있으며, 그 파일도 본체에 바이트로 포함된다.

첫 실행 시 `%APPDATA%/KakaoTalkQt6AdBlocker/reflow-runtime/`에 해시별 캐시를
만들어 실행한다. 본체 종료·트레이 복원·`--stop` 요청은 내부 상태 복원과 연결된다.

산출물: `target/release/kakaotalk-qt6-adblocker.exe`,
`target/release/qt6-updater.exe`.

## 서명 매니페스트 (`update.json`)

```jsonc
{
  // canonical 페이로드 (Python json.dumps와 바이트 동일):
  // json.dumps(payload, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
  "payload": {
    "version": "0.2.0",
    "tag": "v0.2.0",
    "artifact_url": "https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases/download/v0.2.0/kakaotalk-qt6-adblocker.exe",
    "sha256": "<64 hex>",
    "size": 1234567,
    "expires_at": "2027-01-01T00:00:00Z"  // 선택
  },
  "signature": "<ed25519 서명 base64>"
}
```

공개키는 `crates/qt6-app/src/config.rs`의 `UPDATE_PUBLIC_KEY_B64`에 넣고
릴리스한다. 키가 비어 있으면 모든 업데이트 검사가 fail-closed 로 거부된다.
