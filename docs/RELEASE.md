# 릴리스 갱신 안내 (다른 PC에서 그대로 가능)

새 PC에서도 아래 순서대로 하면 같은 산출물을 다시 만들 수 있다.
서명 비밀키는 리포지토리에 절대 커밋하지 않는다.

## 1. 준비물 (최초 1회)

- Windows 10/11 64-bit, PowerShell 5.1+
- Rust (rustup): `rust-toolchain.toml`이 컴파일러 버전을 고정한다. rustup이 없는 버전은 처음 빌드할 때 내려받는다.
  버전을 올릴 때는 `.github/workflows/`의 `ci.yml`·`release.yml`도 같은 값으로 바꾸고 별도 변경으로 검증한다
  - 확인: `rustc --version`, `cargo --version`
- MSVC C++ 빌드 도구 (`scripts/build_native_reflow.ps1`이 `vcvarsall.bat`을 찾는다)
  - Visual Studio Build Tools "C++ 빌드 도구" 워크로드
- Git, GitHub CLI (`gh auth login` 완료)

```powershell
rustc --version
cargo --version
gh auth status
```

## 2. 서명키 준비 (신규 PC 이전 또는 신규 발급)

비밀키 기본 위치: `%USERPROFILE%\.qt6adb\update_signing.key`
(내용: base64 32바이트 시드 1줄. 백업 필수, 공유·커밋 금지)

```powershell
# (A) 기존 키가 있을 때: 안전한 경로로 복사한 뒤 권한 확인
# 예: USB/비밀번호 관리자에서 %USERPROFILE%\.qt6adb\update_signing.key 로 복사

# (B) 키를 새로 발급할 때 (기존 설치본의 자동 업데이트는 끊긴다. 릴리스 노트에 명시)
cargo run -p qt6-app --example sign_update -- --generate-key
# 출력된 PUBLIC_B64를 crates/qt6-app/src/config.rs UPDATE_PUBLIC_KEY_B64에 반영하고 커밋
# 출력된 SECRET_B64를 %USERPROFILE%\.qt6adb\update_signing.key 에 1줄로 저장

# 키-코드 정합 확인 (불일치하면 여기서 중단)
cargo run -p qt6-app --example sign_update -- --key-file $env:USERPROFILE\.qt6adb\update_signing.key --public-key
# 위 출력이 config.rs 값과 같아야 한다
```

키를 교체하면 이전 버전의 `--check-update`/`--update`는 서명 불일치로 거부된다.
키 교체는 메이저 릴리스 노트에 반드시 기록한다.

## 3. 버전 상향

단일 원천: 루트 `Cargo.toml`의 `[workspace.package] version`.
`crates/qt6-app/src/config.rs`의 `VERSION`은 `CARGO_PKG_VERSION`을 그대로 쓴다.

```powershell
# 예: 0.1.3 -> 0.1.4
.\scripts\new_release.ps1 -Version 0.1.4
```

스크립트가 하는 일:

1. `Cargo.toml` 버전 확인·갱신 (이미 맞으면 그대로 둔다)
2. `scripts/build_native_reflow.ps1` 실행 (MSVC 필요)
3. `cargo build --release -p qt6-updater` 후 `cargo build --release -p qt6-app`
   (업데이터를 먼저 빌드해야 앱에 내장 폴백으로 들어간다)
4. EXE의 sha256/size로 `update.json` 페이로드 생성 후 비밀키로 서명
   (`cargo run -p qt6-app --example sign_update` 사용, canonical JSON은 코드와 바이트 동일)
5. 저장소 루트 `update.json` 갱신 + `cargo test committed_update_json` 수준 검증
6. `dist/` 조립 + 서명 매니페스트가 포함된 배포 ZIP 생성
7. 다음 `gh` 명령어를 출력 (기본은 게시하지 않는다)

기본은 드라이런 성격이다. 실제 태그·푸시·릴리스는 `-Publish`를 붙였을 때만 수행한다.
단, 드라이런도 작업 트리는 변경한다(`Cargo.toml` 버전, `update.json` + `update.json.prev-<tag>.bak`).
게시 전 `git status`·`git diff`로 변경분을 반드시 리뷰한다.

### 3-1. 코드 서명 (Authenticode, 선택)

**현재 결정 (2026-12-21): 인증서를 도입하지 않는다.** 릴리스는 미서명으로 게시하고,
`new_release.ps1`은 "code signing skipped" 경고만 출력한다. 이 경고는 정상이다.
README Q3의 SmartScreen [추가 정보]→[실행] 안내를 유지한다.

서명하지 않은 EXE는 SmartScreen "Windows의 PC 보호" 경고를 띄운다. 나중에 코드 서명
인증서(OV/EV)를 들이면 환경 변수만 설정하고 같은 스크립트를 실행한다.

```powershell
$env:QT6ADB_SIGN_THUMBPRINT = '<인증서 지문 40 hex>'   # 또는 아래 두 줄
# $env:QT6ADB_SIGN_PFX = '<PFX 경로>'; $env:QT6ADB_SIGN_PFX_PASSWORD = '<암호>'
.\scripts\new_release.ps1 -Version 0.1.4 -RequireCodeSign
```

- `new_release.ps1`은 네이티브 헬퍼 → 업데이터 → (앱 빌드) → 앱 순서로 서명한다.
  앱이 헬퍼·업데이터를 빌드 시점에 내장하므로 이 순서를 바꾸면 내장 사본이 미서명으로 남는다.
- `update.json`의 해시는 서명이 끝난 앱 EXE로 계산된다 (서명 뒤에 다시 서명하지 않는다).
- 인증서가 없으면 경고만 내고 미서명으로 진행한다. `-RequireCodeSign`이면 실패한다.
- 타임스탬프 서버 기본값은 `http://timestamp.digicert.com`이다 (`QT6ADB_SIGN_TIMESTAMP_URL`).
- CI(`release.yml`)는 저장소 시크릿 `QT6ADB_SIGN_PFX_BASE64`·`QT6ADB_SIGN_PFX_PASSWORD`가
  있을 때만 같은 순서로 서명한다.
- 새 인증서는 평판이 쌓일 때까지 SmartScreen 경고가 남을 수 있으므로 README 안내는 유지한다.

## 4. 검증 게이트 (게시 전 필수)

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
.\scripts\privacy_scan.ps1
.\scripts\smoke_check.ps1
```

### 4-1. 실기 리플로우 검증 (릴리스마다 1회, E-04)

CI에는 넣지 않는다 (품질 게이트 §4 원칙: 실기 카카오톡 테스트는 승인된 별도 세션에서만).
현재 카카오톡 정식 빌드가 실행 중인 PC에서 상주 차단기를 먼저 중지한 뒤 실행한다.

```powershell
.\scripts\live_reflow_check.ps1
```

번들 프로파일보다 새 카카오톡 빌드에서는 컴파일드 핀이 거부하므로, 신뢰를
먼저 확인하고(`--self-check`의 `signer_trusted`, 프로파일 신뢰 서명자) live
이미지 핀을 넘긴다 (상주 차단기가 매일 헬퍼에 넘기는 값과 같다):

```powershell
.\scripts\live_reflow_check.ps1 -PinExe '<exe sha256>' -PinQt '<qt4 comma>'
```

통과하면 아래 고정 스키마의 요약을 `evidence/public/reflow-<YYYY-MM-DD>.json`으로
커밋한다. 전체 기록이 아니라 판정에 필요한 최소 필드만 남긴다.

```json
{
  "evidence_id": "LIVE-QML-REFLOW-2026-12-12",
  "target_version": "26.9.2.447",
  "target_sha256": "<64 hex>",
  "verdict": "HIDDEN_CLEAN",
  "observed_at": "2026-12-12T09:30:01+09:00"
}
```

- `verdict`는 `QT6_QUALITY_GATES.md` §8 용어(`HIDDEN_CLEAN`·`REAPPEARED` 등)만 쓴다.
  광고 미노출 실행은 성공으로 기록하지 않는다.
- 요약에 경로·창 제목·개인정보를 넣지 않는다 (CI 개인정보 스캔이 `*.json`을 검사한다).

`--self-check`는 항상 종료 코드 0으로 보고만 한다.

헬퍼 프로토콜(`native/reflow/reflow_proto.h`의 `REFLOW_PROTOCOL`)을 바꾸면 `crates/qt6-app/src/reflow/protocol.rs`, `.github/workflows/ci.yml`, `scripts/build_native_reflow.ps1`의 값도 함께 바꾼다. `reflow::protocol::tests::protocol_matches_native_header` 테스트가 헤더와 Rust 값의 불일치를 잡는다.
(타깃 없음도 `target_processes: 0` 보고 후 종료 0 — 타깃 부재를 오류로 취급하지 않는다.)

### 업데이트 락이 걸렸을 때

프로토콜 3은 설치 폴더의 락 파일에 대한 배타적 핸들을 인계하고 준비 승인 전 교체를 복구한다.
업데이트 프로세스와 헬퍼가 모두 종료되면 핸들이 해제되고 다시 시도할 수 있다.
락 파일은 남겨 두며, 설치 폴더 쓰기 권한이 없으면 업데이트 오류를 보고한다.

## 5. 게시

```powershell
# 드라이런 산출물 확인 후
.\scripts\new_release.ps1 -Version 0.1.4 -SkipBuild -Publish
```

`-Publish`는 준비된 릴리스만 게시한다. 먼저 `-Publish` 없이 빌드·서명을 완료하고 변경된 Cargo.toml/Cargo.lock/update.json 등을 검토해 현재 브랜치에 커밋한다. 그 뒤 `-SkipBuild -Publish`로 실행한다. 게시 단계에서 새로 빌드하면 검토한 EXE의 해시가 달라질 수 있어 허용하지 않는다.

게시 전 현재 브랜치가 `-Branch`(기본 main)와 일치하고, 추적/미추적 소스 변경이 없으며, 커밋된 workspace·manifest 버전이 요청한 버전과 같은지 확인한다. 만료 시각을 생략하면 준비된 manifest의 값을 재사용한다. 서명·패키지 준비 뒤에도 작업 트리를 다시 검사한 후 태그를 만든다. 두 EXE의 ProductVersion은 요청 버전과 같아야 하며 `-SkipBuild`도 이 검사를 생략하지 않는다.

`-Publish` 동작:

- `git tag v0.1.4` 생성 (이미 있으면 재사용하지 않고 중단)
- `git push origin main v0.1.4` (원격·브랜치가 다르면 인자로 지정)
- `gh release create v0.1.4 --draft`로 초안을 만들고 `kakaotalk-qt6-adblocker.exe`, `qt6-updater.exe`, `update.json`, ZIP을 함께 첨부한다.
- `gh release edit v0.1.4 --draft=false --latest`로 공개한다.
- CI `release.yml`은 별도 빌드 산출물을 보관하고, 공개 릴리스의 본체 해시와 크기를 커밋된 매니페스트에 대조한다. 배포 자산은 서명된 매니페스트를 만든 빌드에서 게시한다.

수동 게시 시 네 자산을 초안에 먼저 첨부한다. `main`에 푸시한 커밋을 태그로 지정하고, 초안에서 본체 EXE의 SHA-256과 크기를 서명 매니페스트와 비교한다. 검증이 끝나면 `gh release edit <tag> --draft=false --latest`로 공개한다. 게시 후 공개 다운로드에서 같은 검증을 반복한다.

## 6. 롤백·복구

- 문제 릴리스는 GitHub Release에서 해당 에셋을 내리고 이전 `update.json` 유효 버전으로 되돌린다.
- `expires_at`이 지난 매니페스트는 클라이언트가 거부한다. 만료 전 다음 릴리스를 게시한다.
- 키 분실 시: 새 키 발급 → 공개키 반영 릴리스를 수동 설치본으로 배포
  (자동 업데이트로는 구 키 서명만 신뢰되므로 자동 마이그레이션 불가).
- 업데이터 프로토콜 3은 설치 경로별 배타 락을 스테이징부터 헬퍼 종료까지
  유지한다. 이전 EXE의 백업과 해시를 저장한 후 단일 이동으로 교체를 시도한다.
  실행 이미지 잠금 때문에 두 번의 이동이 필요한 경우 두 번째 이동 실패 시
  즉시 기존 EXE를 되돌린다.
- 인접 헬퍼가 없거나 호환되지 않으면 내장 헬퍼를 검증해 사용한다. 본체를 실행할 수 없으면 최신 ZIP의 독립 헬퍼를 원래 설치 폴더에서 `--recover`로 실행한다.
- 교체 전 백업과 해시를 만든 후 `.exe.update-pending`을 기록한다. 이 표시가 남아 있으면 본체가 존재해도 이전 EXE를 복구한다. 새 상주 프로세스의 준비 확인은 이벤트 루프 준비를 뜻한다. 실제 카카오톡 레이아웃 적용 여부는 별도 로그로 확인한다.

## 7. 파일·경로 규칙 (다른 PC 호환)

- 절대 경로(`D:\...`, `C:\Users\<이름>\...`)를 스크립트·문서·코멘트에 남기지 않는다.
  저장소 기준은 `$PSScriptRoot\..`, 사용자 기준은 `%USERPROFILE%`, `%APPDATA%`, `%LOCALAPPDATA%`를 쓴다.
- `profiles/beta-*.json`의 target 해시는 카카오톡 베타 바이너리 핀이다 (개인정보 아님).
  세션별 PID·HWND·좌표는 문서에 고정값처럼 기재하지 않고 "예시(세션별 변동)"로 표기한다.
- `evidence/private/`는 git 추적 대상이 아니다. 실측 로그·덤프는 커밋하지 않는다.
- `Cargo.lock`은 추적한다 (바이너리 재현 빌드용). 버전 상향 후 변경분은 함께 커밋한다.

관련 문서: [packaging/README.md](../packaging/README.md),
[privacy 게이트](../scripts/privacy_scan.ps1), [프로파일](../profiles/beta-26.9.2.447.json).

## 릴리스 입력 회귀 검사

`scripts/test_release_validation.ps1`은 임시 Git 저장소와 fixture EXE로 오래된 바이너리, 다른 브랜치, 미커밋 변경, 버전 불일치의 거부를 검사한다. 실제 키·태그·원격 릴리스를 사용하지 않는다. 이 검사는 CI와 dev_check에 포함된다.

Windows VERSIONINFO의 각 버전 성분은 0~65535 범위다. 업데이트 클라이언트의 숫자 파서도 u32 범위를 넘는 성분을 0으로 바꾸지 않고 오류로 거부한다. 이 검사는 버전 메타데이터와 준비한 manifest/소스의 일치를 확인하며, 같은 버전으로 만든 모든 EXE의 빌드 출처를 독립적으로 증명하는 재현 빌드 검사는 아니다.
