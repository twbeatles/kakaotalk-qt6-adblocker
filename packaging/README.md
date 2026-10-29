# 릴리스 패키징 안내

> 다른 PC에서 릴리스를 갱신하려면 [docs/RELEASE.md](../docs/RELEASE.md) 순서대로
> 진행한다. 비밀키는 `%USERPROFILE%\.qt6adb\update_signing.key`에만 두고
> 커밋하지 않는다. 진입점: `scripts/new_release.ps1 -Version x.y.z` (기본 드라이런).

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
.\scripts\build_native_reflow.ps1
cargo build --release -p qt6-app -p qt6-updater
```

레이아웃 제거 실행기는 C로 직접 작성한 네이티브 단일 EXE다
(인젝터 + Qt 페이로드 DLL 내장, 약 0.3MB). 빌드에는 MSVC가 필요하며
추가 런타임 의존성은 없다. 본체에 바이트로 포함되며, 빌드 시 실행기가
없으면 Windows 릴리스 빌드를 중단한다. `QT6_REFLOW_HELPER_PATH`로 다른
빌드 산출물을 명시할 수 있으며, 그 파일도 본체에 바이트로 포함된다.

첫 실행 시 `%APPDATA%/KakaoTalkQt6AdBlocker/reflow-runtime/`에 해시별 캐시를
만들어 실행한다. 본체 종료·트레이 복원·`--stop` 요청은 내부 상태 복원과 연결된다.
실행 원리·프로토콜은 `native/reflow/` 소스와
`scripts/experimental/qt_reflow_agent.js` (동작 명세) 참조.

`build_native_reflow.ps1`은 빌드 후 self-test를 실행한다: 프로토콜 토큰, 펜스,
SHA-256 대조, GUI 마샬 수명(`native/reflow/marshal_selftest.c`, 약 15초 소요).
하나라도 실패하면 헬퍼를 내놓지 않는다.

산출물: `target/release/kakaotalk-qt6-adblocker.exe`,
`target/release/qt6-updater.exe`.

## 릴리스 체크리스트

1. `Cargo.toml`의 `[workspace.package] version` 상향 (`Cargo.lock` 갱신 포함).
2. `.\scriptsuild_native_reflow.ps1` → `.\scripts\dev_check.ps1` (fmt, clippy, test 전부 통과).
3. `cargo build --release -p qt6-app -p qt6-updater`.
4. 코드 커밋을 `main`에 푸시한다 (CI가 같은 게이트를 돌린다).
5. 로컬에서 만든 EXE의 SHA-256·크기로 `update.json` 페이로드를 작성하고 비밀키로 서명한다.
   `expires_at`은 게시일로부터 1년 이내로 둔다.
6. `gh release create vX.Y.Z`에 `kakaotalk-qt6-adblocker.exe`, `qt6-updater.exe`,
   `update.json` 3종을 **함께** 첨부한다. 클라이언트는
   `releases/latest/download/update.json`을 읽으므로, `update.json`이 없는 릴리스를
   최신(Latest)으로 두면 모든 설치본의 업데이트 확인이 실패한다.
7. 서명된 `update.json`을 저장소에 커밋한다 ("Release record" 커밋).
8. 게시된 EXE로 `--check-update`를 실행해 서명·버전 판정을 확인한다.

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
