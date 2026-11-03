# Project Audit — Release & Update Inputs

- 일자: 2026-11-03 (Asia/Seoul)
- 기준: main @ 51a1613, workspace v0.1.8. 이전 감사의 UI·원격 작업·복원·설정 수정과 별도 범위다.
- 기존 사용자 변경: native/reflow/profile_pins.h. 감사 및 수정 중 바이트를 변경하지 않았다.
- 방법: 문서/기존 조치 확인 → CodeGraph 호출 탐색 → 미인덱스 PowerShell 직접 확인 → 상위 보호 장치 반증 → fixture·회귀 검사 → 수정.

## 1. Executive Summary

배포 준비와 게시 경계, 업데이트 숫자 입력을 감사했다. **Medium 2건, Low 1건을 Confirmed로 판정하고 수정했다.** Critical/High나 실제 사용자 데이터 손상은 확인하지 못했다. 조치 전 전체 위험도는 이 범위에서 중간이며, 주요 영향은 배포 버전·EXE·태그의 불일치다.

1. 오래된 EXE로 새 버전 manifest를 만들 수 있는 SkipBuild 경로를 차단했다.
2. 미커밋 변경과 다른 브랜치의 HEAD에 태그를 만드는 Publish 경로를 차단했다.
3. u32 범위를 넘는 버전 성분을 0으로 바꾸던 파서를 오류 반환으로 바꿨다.

실제 배포·태그·원격 릴리스는 실행하지 않았다. 동일 버전의 바이너리가 특정 소스 커밋에서 빌드됐다는 독립적 증명까지 추가한 것은 아니다.

## 2. Project Understanding

README, docs/RELEASE.md, 기존 PROJECT_AUDIT/AUDIT_REMEDIATION 및 build/CI 설정을 확인했다. CLAUDE.md와 저장소 AGENTS.md는 없으며 대화에서 제공된 개발 지침을 적용했다.

```text
new_release -Version
 → workspace 버전 갱신 → 서명키 공개키 대조 → native/Rust build 또는 SkipBuild
 → EXE hash/size → sign_update → update.json → 서명 검증 → dist/ZIP
 → 선택적 git tag/push → GitHub Release upload

check_for_update
 → manifest 서명/채널/태그/크기/만료 확인 → is_newer → version_tuple
 → 업데이트 제공 또는 오류/NoUpdate

run_update → acquire_instance_for_update → apply_update
 → prepare_update → 파일 락/스테이징 → helper → 교체/준비 확인
```

파일 산출물은 Cargo.toml/Cargo.lock/update.json, target/release EXE, dist/ZIP이다. DB·SQL 경로는 없다. 외부 의존성은 Rust/MSVC, Git, 게시용 gh 및 GitHub다. fixture는 GitHub와 실제 비밀키를 사용하지 않는다.

## 3. Audit Coverage & Limitations

- CodeGraph: acquire_update_lock/prepare_update/launch_helper, version_tuple/is_newer, canonical_payload_python/manifest parser, run_update/acquire_instance_for_update, stop_running_watcher의 호출과 보호 장치를 확인했다.
- CodeGraph가 변경을 표시한 Rust 파일은 현재 디스크 소스로 보완했다. PowerShell release script는 인덱스에 없다고 응답해 직접 확인했다.
- 직접 확인: scripts/new_release.ps1, release 관련 문서/CI/dev_check, updater의 부모 종료 대기·락 인계, 예제 서명 도구의 입력/공개키 출력 계약.
- 실제 원격 GitHub 게시, 실제 키 서명, 사용자 설치본 업데이트, package ZIP 게시를 수행하지 않았다.
- 이전 범위의 실제 카카오톡·DPI·OS 종료·장시간 미실행 항목은 이번 검사로 해소됐다고 보지 않는다.

### 반증 후 확정 이슈에서 제외한 후보

**업데이트 파일 락 생성의 삭제 경쟁:** staging 함수만 보면 exists 확인과 remove/create_new 사이에 경쟁 창이 있다. 그러나 운영 CLI는 run_update → acquire_instance_for_update → stop_running_watcher(hold=true)로 단일 인스턴스 mutex를 프로세스 종료까지 유지한 후 prepare_update에 진입한다. 정상 CLI 두 개의 준비 단계가 동시에 락을 생성한다는 주장은 이 상위 보호 장치로 반증되어 이번 확정 버그로 등록하지 않았다. 공용 함수를 독립 coordinator로 사용할 경우나 장시간 중단 후 stale marker 처리의 재설계는 별도 검증 대상이다.

## 4. High-Risk Issues

절 제목은 기존 보고서 형식을 따른다. 아래 개별 우선순위를 High로 올려 세지 않았다. 모두 수정 완료 상태다.

### [REL-001] SkipBuild에서 배포 버전과 EXE 버전이 달라도 서명 가능

- **위치:** scripts/new_release.ps1의 SkipBuild 분기 이후 EXE 확인·서명 단계.
- **우선순위:** Medium
- **신뢰도:** Confirmed (코드 흐름 및 실제 script route fixture)
- **문제:** 파일 존재만 확인하고 요청한 Version을 서명 도구에 넘겼다. EXE의 ProductVersion은 확인하지 않았다.
- **발생 조건:** 과거 target/release EXE를 둔 채 다른 버전으로 -SkipBuild를 실행.
- **영향:** manifest는 새 버전을 가리키지만 설치되는 앱은 과거 버전일 수 있다. 업데이트 반복 제공·잘못된 버전 안내 가능성. 실제 배포 피해는 미재현.
- **근거:** sign_update는 EXE 바이트의 hash/size를 계산하지만 요청 버전과 리소스 버전을 대조하지 않는다.
- **반증 확인:** 서명 검증은 서명된 문서의 진위를 보장하며 버전 의미를 검사하지 않는다. 다운로드 hash가 일치해도 구 EXE가 승인될 수 있다. SkipBuild는 빌드 단계의 버전 반영도 우회한다.
- **호출/영향 범위:** release script → sign_update → manifest → client version 비교 → updater. script 부분은 CodeGraph 미인덱스이며 Rust 연결은 graph와 서명 도구 소스로 확인.
- **수정:** release_validation.ps1의 Assert-ReleaseArtifacts가 앱과 helper 양쪽 ProductVersion을 Version.0과 비교한다. Windows VERSIONINFO의 각 성분 범위도 검사한다.
- **회귀:** fixture repo의 실제 new_release -SkipBuild를 오래된 Windows EXE와 mock 공개키 추출로 실행. 서명 이전에 버전 불일치로 거부되고 update.json.new가 없음을 확인.

### [REL-002] Publish가 변경된 작업 트리를 기존 HEAD에 태그할 수 있음

- **위치:** scripts/new_release.ps1의 버전/manifest 갱신과 최종 git tag/push 분기.
- **우선순위:** Medium
- **신뢰도:** Confirmed (코드 흐름; 실제 게시 미실행)
- **문제:** 스크립트가 Cargo.toml/update.json을 변경한 뒤 검토·커밋 절차를 출력만 하고, Publish에서는 곧바로 git tag를 실행했다. 현재 브랜치와 push 대상 Branch도 대조하지 않았다.
- **발생 조건:** 변경을 커밋하지 않은 채 Publish를 실행하거나 현재 브랜치와 Branch 인자가 다를 때.
- **영향:** 태그 소스와 업로드할 산출물/manifest가 달라지거나 다른 브랜치를 push할 수 있다. GitHub 또는 사용자 파일 파괴를 확인한 것은 아니다.
- **근거:** git tag는 작업 트리 변경을 커밋하지 않으며 기존 HEAD에 태그한다. 기존 script에는 변경/브랜치 거부 gate가 없었다.
- **반증 확인:** Cargo 테스트와 서명 검증은 현재 작업 트리를 검사하므로 HEAD 일치를 증명하지 않는다. Git tag 자체도 미커밋 변경 때문에 실패하지 않는다. 출력된 수동 commit 안내는 Publish 실행을 막는 장치가 아니었다.
- **호출/영향 범위:** release 준비 → 선택적 tag/push/gh. PowerShell source로 확인했으며 게시를 수행해 입증하지 않았다.
- **수정:** Publish에는 SkipBuild를 요구해 준비·검토와 게시를 분리한다. 시작 전과 준비 뒤에 clean tree, 현재 브랜치, committed workspace/manifest version/tag를 검사한다. 만료 시각 생략 시 기존 값을 재사용해 게시 시각만으로 manifest가 달라지는 것을 피한다.
- **회귀:** 독립 Git repo에서 정상 committed fixture 승인, 다른 브랜치/다른 버전/추적 파일 변경/미추적 소스 거부, 거부 뒤 태그가 없음을 확인.

### [REL-003] 버전 정수 overflow를 0으로 비교

- **위치:** crates/qt6-app/src/update/version.rs, version_tuple.
- **우선순위:** Low
- **신뢰도:** Confirmed (직접 회귀 테스트)
- **문제:** 숫자로만 된 성분도 u32 파싱 실패 시 unwrap_or(0)으로 바꿨다.
- **발생 조건:** 4294967296처럼 u32 최대값을 초과하는 숫자를 비교할 때.
- **영향:** 유효하지 않은 버전이 정상 0 성분으로 비교돼 NoUpdate 또는 잘못된 버전 순서를 만들 수 있다.
- **근거:** 기존 map(parse.unwrap_or(0))는 문자열 구문만 검사하고 수치 범위를 무시했다.
- **반증 확인:** 운영 manifest의 서명은 먼저 검증한다. 따라서 임의 네트워크 공격자가 서명 없이 이 입력을 주입한다는 위험으로 확대하지 않는다. 다만 publisher의 잘못된 서명 payload나 재사용되는 공개 버전 API의 입력 오류는 남는다. 공식 일반 릴리스 버전에서는 드문 조건이므로 Low다.
- **호출/영향 범위:** CodeGraph의 parse_and_verify_manifest_with_key → is_newer → version_tuple.
- **수정:** 성분 파싱을 Result로 수집하고 overflow를 오류로 반환한다.
- **회귀:** u32::MAX는 정확히 유지, MAX+1 및 매우 긴 숫자는 version_tuple/is_newer 양쪽에서 Err.

## 5. Potential Functional Gaps

- **Confirmed Gap:** EXE의 같은 제품 버전과 manifest 해시를 확인하는 것은 해당 커밋으로부터의 재현 빌드·서명된 provenance를 증명하지 않는다. 별도 빌드 출처 증거가 필요하면 후속 범위로 다룬다.
- **추정:** 업데이트 파일 락을 public API만으로 여러 coordinator가 직접 사용할 계획이 있다면 OS 소유권 락·명시적 handoff를 검토할 수 있다. 현 CLI의 확정 동시성 버그로 분류하지 않았다.
- **Confirmed Gap:** GitHub 실제 게시와 원격 CI 결과는 이번 로컬 fixture로 확인할 수 없다. 계정 정지 403이 이전 작업에서 관측됐으며 원격 상태를 로컬 성공으로 대체하지 않는다.

## 6. Documentation Mismatches

기존 RELEASE 문서는 드라이런 다음 Publish를 실행하도록 안내했지만 검토/commit을 실행상 필수로 만들지 않았다. 이제 준비 → 검토/commit → SkipBuild+Publish 순서, 동일 브랜치·clean tree·두 EXE 버전 검사와 fixture 실행법을 명시했다. Windows 버전 성분 범위와 검증의 한계도 추가했다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

REL-001/002: 산출물 버전 및 게시할 commit gate 추가 — 완료.

### Phase 2 — Stability

REL-003: overflow 오류 반환, 릴리스 입력 경계 검사 — 완료.

### Phase 3 — Structural

공유 read-only PowerShell 검증 함수를 분리하고 isolated release fixture를 CI/dev_check에 연결 — 완료. 재현 빌드·독립 provenance는 별도 기능 후보이며 이번 범위의 필수 수정으로 간주하지 않는다.

## 8. Test Recommendations

### 실행 완료

- scripts/test_release_validation.ps1: PASS. 임시 repo/EXE/mocked 공개키 출력만 사용. 실제 키·원격·게시 없음.
- 전체 PowerShell parser 검사: PASS. new_release/validation의 UTF-8 BOM 유지.
- cargo test --workspace --offline --locked: PASS.
- cargo clippy --workspace --all-targets --offline --locked -- -D warnings: PASS.
- cargo test -p qt6-app --example sign_update --offline --locked: PASS (4/4).
- cargo build --release --offline --locked -p qt6-app -p qt6-updater: PASS.
- cargo fmt --all: 실행. 최종 --check 및 git diff --check도 마무리 검증에 포함.

### 외부 환경 검증

실제 GitHub 테스트 저장소에서 준비 commit과 tag/업로드 manifest·EXE hash가 같은지 검증하는 E2E는 NOT_RUN. 실제 키를 쓰는 릴리스 서명·업로드도 NOT_RUN. 독립 테스트 채널과 별도 게시 범위가 정해졌을 때 실시한다.

## 9. Final Assessment

| 항목 | 조치 후 평가 | 근거 |
| --- | --- | --- |
| Functional Correctness | Acceptable | 잘못된 산출물 버전·overflow 거부, 정상 버전 비교 회귀 통과 |
| Runtime Stability | Acceptable | 이번 변경은 버전 입력과 배포 경계에 한정. UI 런타임 전체를 재평가한 것은 아님 |
| Data Integrity | Acceptable | 사용자 채팅/설치본 변경 없음. 게시 전 commit/manifest 정합 gate 추가 |
| Error Resilience | Acceptable | 불일치는 서명/태그 전에 명시적 오류로 중단 |
| Cross-platform Robustness | Acceptable | Windows PowerShell 5.1 fixture 통과. 다른 OS 실제 게시 미검증 |
| Test Confidence | Acceptable | 실제 script route와 독립 Git fixture 통과. 원격 게시/provenance는 범위 밖 |

우선 수정할 세 문제였던 **REL-001 산출물 버전**, **REL-002 게시 commit**, **REL-003 overflow**는 모두 조치했다. 위 평가는 이 감사 범위에 한정한다.
