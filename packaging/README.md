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

## 빌드

```powershell
cargo build --release -p qt6-app -p qt6-updater
```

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
