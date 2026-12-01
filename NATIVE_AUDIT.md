# Native Audit — reflow helper (`native/reflow`)

- 감사일: 2026-12-01 (UTC)
- 대상: `native/reflow/` C 코드 전체(`injector.c`, `payload.c`, `qtlive.c/h`, `validate.c/h`,
  `reflow_proto.h`, `profile_pins.h`, 셀프테스트 6종), `scripts/build_native_reflow.ps1`,
  Rust 연동부(`reflow/protocol.rs`, `reflow/runtime.rs`, `reflow/diagnosis.rs`,
  `reflow/state.rs`, `crates/qt6-app/build.rs`)
- 방식: 전수 정독 + CodeGraph 호출관계 + 산술 모델 검증. 코드 수정 전 감사 기록이다.
- 제한: 감사 환경에 MSVC가 없어 네이티브 빌드·셀프테스트를 실행하지 못했다
  (`cl`, `gcc`, `clang` 모두 없음). C 변경의 컴파일 검증은 CI(`build_native_reflow.ps1` +
  6종 셀프테스트 + `--test-gates` + sha256 oracle + marshal 자가진단)에 위임하며,
  본 감사에서는 산술 모델(Python 시뮬레이션)로 경계 조건을 검증했다.

## 1. Executive Summary

네이티브 헬퍼의 안전 설계는 전반적으로 견고하다. 원격 작업은 30초 타임아웃 +
단일 비행(single-flight) + GUI 마샬 단일 슬롯으로 직렬화되고, 모든 Qt 쓰기는
구조·기하 펜스(`validate.c`)와 소유 Loader 식별(QML id·클래스·부모 체인·포인터)을
통과한 뒤에만 일어난다. Qt 버전 드리프트는 Qt DLL 해시 핀(`profile_pins.h` +
호스트 `--pin-exe/--pin-qt`)으로 차단하고, 모듈 경로도 검증한다.

그러나 페이로드 진단 경로에서 **타깃 프로세스 스택을 깨뜨리는 실제 결함 1건**을
코드 흐름상 확정했다. `describe_deepest`의 `snprintf` 누적 계산이 잘림을 고려하지 않아
특정 체인 깊이·클래스명 길이 조합에서 `size_t` 길이가 언더플로우하고, 이후 쓰기가
스택 범위를 벗어난다. 호출 조건(불완전 관측 + 깊은 체인)은 실사용에서 도달 가능하고,
영향은 카카오톡 프로세스 크래시(사용자의 채팅 앱 중단)다.

전체 위험도: **높음(High)** — N-001 1건 때문이며, 수정은 3줄로 확정적이다.

가장 중요한 문제:

1. `N-001` — `describe_deepest` 스택 버퍼 오버플로우 (High / Confirmed). 수정한다.
2. `N-002` — `emit_report_json` 잘림 미검사 (Low / Likely, 현재 도달 불가). 함께 경화한다.
3. 잔여 Gap — PID 재사용 주입 창, 256개 초과 최상위 창 거부, 세션 공유 중단 파일.

데이터 손상/유실 가능성: 헬퍼 자체는 파일·레지스트리를 쓰지 않고(상태 파일은 인젝터 소유),
QML 쓰기는 Loader `visible` 1비트에 한정된다. N-001이 터지면 타깃 크래시로 끝나며,
채팅 데이터(서버 보관) 손실은 아니다. 미전송 입력 등 메모리 상태는失う 수 있다.

가장 먼저 수정할 영역: `native/reflow/payload.c` 진단 출력 2곳 (N-001 확정 수정 + N-002 경화).

## 2. Project Understanding

### 목적·위치

카카오톡(Qt6) 하단 광고 Loader를 숨기고 대화 목록을 확장하는 기본 적용 경로.
Rust 런타임(`ReflowRuntime::ensure_running`)이 프로토콜·해시 검증된 헬퍼 EXE를
`%APPDATA%\KakaoTalkQt6AdBlocker\reflow-runtime\`에 풀고 `--apply --hold`로 기동하면,
헬퍼가 대상 프로세스에 페이로드 DLL을 주입(`CreateRemoteThread` + `LoadLibraryW`)해
QML 트리를 직접 정리한다. 레거시 Win32 `SW_HIDE` 경로와 별개이며, 실패하면 레거시로
폴백하지 않고(기본 경로) 재시도 백오프를 탄다.

### 핵심 실행 흐름

```text
Rust ensure_running → pins 계산 → helper --apply --hold --pid --control-dir --session-id --parent-pid
  → injector verified_image (exe명 + exe 해시 + Qt DLL 4개 해시)
    → acquire_target_lock (Local\KakaoTalkQt6Reflow-<pid>, 타깃별 직렬화)
      → stage_payload_dll (리소스 → 해시명 DLL, 해시 재확인)
        → inject_payload (VirtualAllocEx + WriteProcessMemory + CreateRemoteThread(LoadLibraryW)
             → 모듈 열거로 주입 확인 → RVA로 ReflowOp 해석)
          → OP_INSPECT (walk → 펜스 → JSON) → 거부면 종료
          → OP_APPLY (펜스 → 소유권 게시 → set_visible(0) → 지오메트리 재확인)
            → 1초 후 OP_INSPECT 재확인 → verify_reflow_geometry → 상태 APPLIED_EXPERIMENT 기록
              → --hold: 600ms 간격 OP_MAINTAIN (walk-up 소유 확인 + 재표시 시 재은닉)
                → 중지 요청/부모 종료/타깃 종료 시 OP_RESTORE → postcondition 확인 → RESTORED 기록
```

### 데이터·상태

- 타깃 공유 제어 블록 `ReflowBlock`(65,640바이트, 컴파일타임 크기 단언): op/hwnd/판정 +
  소유 Loader 포인터 + 지오메트리 + JSON(65,536 cap).
- 제어 디렉터리 상태 파일: `qt-reflow-state.json`(원자 tmp+rename),
  `qt-reflow.stop`(존재 여부 신호), `qt-reflow-runtime.lock`(LockFileEx 단일 비행),
  `*-inspect/apply/restored/gates.json`(진단 아티팩트).
- 페이로드 DLL은 상태를 갖지 않는다. 소유권은 `loader_ptr` + QML id/클래스 walk-up으로 매번 재확인.

### 외부 의존성

- MSVC x64 (`cl /W3 /WX`), Windows SDK (`rc.exe`), `psapi/user32/kernel32`.
- 대상의 자체 Qt6 DLL 4개(`GetProcAddress`로 서명 고정 호출, SDK 불필요).
- 핀 소스: `scripts/experimental/reflow-profile.json` → 빌드 시 `profile_pins.h` 재생성.
  호스트 핀이 있으면 그것을 우선하고, 없으면 빌드 핀으로 폴백한다.

## 3. Audit Coverage & Limitations

### 실제 확인한 모듈

- `injector.c` 전체 (1,104행): 옵션 파싱, 타깃 검증, 주입·원격 op·언로드 수명,
  적용→재확인→복원→사후조건 흐름, hold 루프, 세션 락, 상태 파일 기록.
- `payload.c` 전체: `ReflowOp` 디스패치, inspect/apply/restore/maintain/set-visible,
  JSON 방출, `describe_deepest`.
- `qtlive.c/h` 전체: Qt proc 테이블, QList/QString 디코더, walk DFS(+SEH),
  GUI 마샬 슬롯 머신, walk-up maintain(+SEH), main 창 발견.
- `validate.c/h` 전체: 펜스 10여 종 + canned 게이트 테스트 8케이스.
- 셀프테스트 6종 전수: `walk`/`marshal`/`session_lock`/`remote_load`/`payload`/`sha`.
- `build_native_reflow.ps1` 전체: 핀 재생성, DLL→리소스→EXE 빌드(`/WX`),
  6종 셀프테스트 + 프로토콜 + 게이트 + sha oracle + marshal 자가진단 순서.
- Rust 연동: `protocol.rs`(프로토콜 대조), `runtime.rs`(생명주기),
  `diagnosis.rs`(종료 진단), `state.rs`(잔재 감지), `build.rs`(헬퍼 내장).

### CodeGraph로 분석한 호출 관계

- `ReflowBlock`→`payload.c` 단일 사용, `acquire_target_lock` 단일 세션 직렬화,
  `run_remote_op`↔`ReflowOp` opcode 5종, `stop_with`→헬퍼 종료 대기의 Rust 측 호출 사슬.
  CodeGraph는 C 심볼의 선언·참조까지만 보고, 생애·스레드 분석은 직접 정독으로 보완했다.

### 실행한 검증

- C 컴파일·셀프테스트: **미수행** (MSVC 없음). CI 게이트가 커버한다.
- `describe_deepest` 경계 산술: Python 시뮬레이션으로 구 코드 오버플로우 조합 존재와
  신 코드 불변식(`at ≤ 512`, 길이 언더플로우 없음)을 전수(클래스 길이 1~127 × 깊이 0~24) 검증.
- Rust 측: `cargo test --workspace` 전부 통과(헬퍼 계약 테스트 `protocol_matches_native_header` 포함).
- N-001 도달 조건(불완전 관측 + 깊은 체인)의 현실성은 `WALK_MAX_DEPTH=64` 상향 근거
  (실측 QML 체인, `reflow_proto.h` 주석)와 대규모 채팅방 노드 수로 뒷받침된다.

### 확인하지 못한 것

- 실기 주입·복원 (카카오톡 없음), 256+ 창·64+ 깊이 트리 실측, 크래시 덤프 재현.
- `scripts/experimental/qt_reflow_agent.js` 원본과의 줄 단위 대조 (주석상 mirror 선언, 코드만으로 동등성 미검증).

## 4. High-Risk Issues

### N-001 `describe_deepest` 스택 버퍼 오버플로우 (타깃 크래시)

- **위치:** `native/reflow/payload.c` `describe_deepest` (호출: `walk_and_validate` →
  `reflow_validate` == `RES_INCOMPLETE` 시)
- **우선순위:** High
- **신뢰도:** Confirmed (코드 흐름 + 산술 모델로 확정, 실기 재현은 못함)
- **문제:**
  진단 문자열을 쌓는 루프가 `snprintf`의 반환값(출력 예정 길이)을 그대로 누적한다.
  잘리면 `at`이 실제 기록 끝을 앞서가고 `left`(`size_t`)가 언더플로우한다.
  다음 반복의 `snprintf(at, left, ...)`는 스택 버퍼(`o->deep[512]`) 밖 주소에 거대 상한으로
  쓰기를 시도해 타깃(카카오톡) 프로세스의 스택을 깨뜨린다. `OpCtx` 자체가 원격 스레드
  스택에 있어 복귀 주소·프레임까지 손상될 수 있다.
- **발생 조건:** (a) 관측 불완전(`incomplete=1`: 노드 상한·깊이 상한·스택 한도 중 하나) +
  (b) 최심 체인의 누적 클래스명 길이가 512 경계를 특정 형태로 넘어설 때.
  예: 항목당 60자 클래스명이 9개 이상 이어지면 9번째 반복에서 길이 언더플로우 후 범위 밖 쓰기.
  모델 검증 결과 1~127자 × 0~24깊이 중 다수 조합에서 구 코드가 범위를 벗어난다.
- **영향:** 타깃 프로세스 스택 메모리를 최대 수 KB까지 벗어나 덮어쓴다.
  깊이 24·클래스명 60자 조합에서 버퍼 끝을 약 950바이트 초과하며, 이름이 길수록 초과분이 커진다.
  덮어쓰는 위치가 스택 레이아웃에 따라 달라 크래시·오동작·무증상 중 어느 하나로 나타나며,
  정상 사용(대규모 채팅방·깊은 QML 체인 + 일시적 불완전 관측)에서 도달 가능하다.
  헬퍼·런처 프로세스 자체 손상이나 권한 상승은 아니다.
- **근거:**
  ```c
  for (i = n - 1; i >= 0 && left > 16; i--) {
      const char *cls = o->report.nodes[chain[i]].cls;
      int w = snprintf(at, left, "%s%s", at == o->deep ? "" : ">", cls);
      if (w < 0)
          break;
      at += w;            /* 잘리면 실제 끝을 앞서간다 */
      left -= (size_t)w;  /* w > left면 size_t 언더플로우 → 이후 쓰기가 범위 밖 */
  }
  ```
  `left`는 `size_t`이므로 `left -= w` (`w > left`)가 0 아래로 내려가지 않고 거대값이 된다.
  루프 조건 `left > 16`은 이를 막지 못한다.
- **반증 확인:**
  SEH(`qt_walk`)는 워크 중 접근 위반만 잡고, 이 오버플로우는 워크 이후 진단 출력에서
  일어나므로 보호받지 못한다. `emit_escaped`는 같은 파일 안에서 `at + n >= cap` 검사를
  하므로 패턴 자체는 이미 파일 내에 올바른 선례가 있다. 호출 조건이 `RES_INCOMPLETE`로
  제한되지만, 불완전 관측은 설계상 일상 경로(상한 도달)라서 도달 불가 방어막이 아니다.
  JSON 경로(`print_block_json`의 `%.*s`)는 길이를 신뢰하므로 별개로 안전하다.
- **호출/영향 범위:** `describe_deepest` 호출자는 `walk_and_validate` 1곳.
  같은 파일의 `emit_report_json`(N-002)도 동일 관용구를 쓰나 도달 조건이 다르다.
  인젝터·런처에는 영향이 없고, 오버플로우는 타깃 프로세스 안에서만 발생한다.
- **권장 수정 방향:** 항목이 안 들어가면 중단한다:
  `if (w < 0 || (size_t)w >= left) break;` 추가. `left`는 절대 언더플로우하지 않고
  `at`은 항상 버퍼 안에 머문다 (모델 검증 완료).
- **필요한 회귀 테스트:**
  C (`walk_selftest.c` 확장 또는 신규 케이스): 깊이 24·클래스명 60자 규모의 합성 체인에서
  `describe_deepest` 동등 로직이 512바이트를 넘지 않고 NUL 종료됨을 단언.
  본 감사 환경에는 MSVC가 없어 CI(`build_native_reflow.ps1`)에서 실행해야 한다.

### N-002 `emit_report_json` 잘림 미검사 (동일 관용구, 현재 도달 불가)

- **위치:** `native/reflow/payload.c` `emit_report_json`
- **우선순위:** Low
- **신뢰도:** Likely (패턴 확정, 도달은 현재 입력 크기로 불가)
- **문제:** 5곳의 `snprintf` 뒤에 `n < 0`만 검사하고 `at += n`을 무조건 수행한다.
  `b->json` 65,536바이트에 실제 내용은 4개 노드(수 KB)라 현재는 도달 불가하지만,
  N-001과 동일한 관용구이며 필드 상한이 바뀌면 같은 붕괴가 재현된다.
- **발생 조건:** 현재 고정 크기 필드(`id[64]`, `cls[128]` × 4)로는 도달하지 않는다.
 향후 필드가 늘어나거나 노드 수가 바뀌면 도달 가능해진다.
- **영향:** 도달 시 타깃 스택 손상 (N-001과 동일). 현재는 영향 없음.
- **근거:** N-001과 동일한 `at += n` 패턴 5곳. `emit_escaped`는 경계 검사를 하지만
  그 앞뒤의 고정 `snprintf`는 검사하지 않는다.
- **반증 확인:** `REFLOW_JSON_CAP` 65,536 대비 실제 최대 출력 수 KB. `json_len >= CAP`
  검사가 인젝터에 있어 잘린 블록도 버려지므로(방어막은 있으나 원인 제거는 아님).
- **권장 수정 방향:** 각 사이트에 `if (n < 0 || at + n >= (int)sizeof(b->json)) return -1;` 추가.
- **필요한 회귀 테스트:** 상한 경계 단위 테스트 (가득 찬 버퍼에서 `RES_FENCE` 반환 단언).

## 5. Potential Functional Gaps

- **Gap 1 — 검증→주입 사이 PID 재사용 창 (Likely Gap → §10에서 재확인 펜스 구현).**
  `verified_image`의 해시 검증과 `OpenProcess`·주입 사이에 프로세스 시작시각 재확인이 없다
  (Rust 측은 `process_start_time`으로 확인하지만 헬퍼는 모른다).
  재사용된 PID가 다른 프로세스면 페이로드 펜스(QML 트리·Loader 식별)가 거부해 무조작으로 끝나고,
  새 카카오톡 인스턴스면 같은 서명·핀·펜스를 통과해 수렴한다. 현재 버그가 아니라 관찰로 기록한다.
- **Gap 2 — 256개 초과 최상위 창이면 관측 거부 (추정 → §10에서 4096으로 상향, CI 검증 대기).**
  `qt_walk_body`의 `windows[256]` 상한 초과 시 `RES_FENCE`로 전체 관측을 거부한다
  (fail-closed). 창을 수백 개 띄우는 사용자는 차단이 동작하지 않는다. 안전 선택이므로 수정이 아닌
  상향·분할 열거 검토 항목으로 기록한다.
- **Gap 3 — 세션 공유 중단 파일 간섭 (Likely Gap, PROJECT_AUDIT ISSUE-003의 잔여).**
  `qt-reflow.stop`은 존재 여부만 보고 세션을 구분하지 않으며 제어 디렉터리도 세션 공유다.
  한 세션의 종료가 다른 세션 헬퍼를 함께 detach시킬 수 있다. 잔여 조건은
  Local 폴백 + 멀티 세션이다.
  수정은 중단 파일 세션 스코핑으로 해결했다 (→ §10). `watch-stop.request`(앱 수준 신호)는
  공유가 남으며, 중지 의도라 무해한 범위로 둔다.
  (참고: `Global\` 뮤텍스 도입으로 권한 보유 환경의 동시 실행 자체는 차단되므로 잔여 조건은 좁다.)
- **Gap 4 — 인젝터 진단 아티팩트 잘림 (관찰 → §10에서 잘림 명시로 개선).**
  `REFLOW_APPLY_FILE`용 `extra` ترکیب 시 `(void)n`으로 잘림을 무시한다.
  실제 before/after는 4노드 리포트(수 KB)라 도달 불가이며, 아티팩트도 진단용이라 영향은 미미하다.

추정 항목을 현재 버그로 표현하지 않는다.

## 6. Documentation Mismatches

- 없음(본 범위). `REFLOW_PROTOCOL "qt6-reflow/3"`은 Rust `REFLOW_PROTOCOL`과 문자열 동기화가
  테스트(`protocol_matches_native_header`)로 강제된다. `HELPER_BYTES` 내장 규약(`build.rs`)과
  `missing_helper_message`의 스크립트명도 일치한다.
- `reflow_proto.h`의 "agent와 line-for-line 동일" 선언은 주석 주장이며,
  `qt_reflow_agent.js`와의 줄 단위 대조는 본 감사에서 수행하지 않았다 (불일치가 아니라 미검증).

## 7. Recommended Fix Plan

### Phase 1 — Immediate (타깃 안전)

1. N-001: `describe_deepest` fit-or-stop 수정 (본 감사에서 수정 + 모델 검증).
2. N-002: `emit_report_json` 5곳 잘림 검사 추가 (같은 수정분).

### Phase 2 — Stability (관측·진단)

3. Gap 2: 최상위 창 256 상한의 분할 열거 또는 상향 (fail-closed 유지).
4. Gap 4: 진단 아티팩트 잘림 시 `{"truncated":true}` 명시.

### Phase 3 — Structural (프로토콜·테스트)

5. Gap 3: 중단 파일 세션 스코핑 (인젝터 + Rust 상태 파일 규약 변경, 별도 설계 필요).
6. Gap 1: 헬퍼 `verified_image`에 프로세스 시작시각 재확인 추가 (Rust가 넘겨주는 `--parent-start` 성격).
7. C 회귀 케이스 추가: 깊이 24·60자 체인 `describe_deepest` 경계 테스트 (CI 실행).

## 8. Test Recommendations

- **Unit (C, CI)** — `describe_deepest` 경계: 깊이 24, 클래스명 1/16/60/127자 조합에서
  출력이 512바이트 이내 + NUL 종료 + `left` 언더플로우 없음을 단언. 본 감사의 Python 모델이
  구 코드 실패 조합과 신 코드 통과를 이미 확인했으므로 케이스 입력으로 재사용한다.
- **Unit (C, CI)** — `emit_report_json` 가득 참: 버퍼 상한 근처에서 `RES_FENCE` 반환 단언.
- **Integration (실기)** — 대규모 채팅방(수천 노드)에서 `OP_INSPECT`가 `incomplete=1` +
  `validate:incomplete`로 거부하고, 타깃이 생존함을 단언 (N-001 수정 전후 비교).
- **Integration (실기)** — 256+ 창 환경에서 관측 거부 + 무조작 + 타깃 생존 단언.
- **Concurrency** — 유지(hold) 중 GUI 5초 초과 hang 주입 시 `RES_MARSHAL_TIMEOUT` →
  Rust 백오프 → 타깃 생존 + 좀비 스레드 미증식 단언.
- **Regression** — 기존 6종 셀프테스트 + `--test-gates` 8케이스 + sha oracle + marshal 4케이스를
  수정 후에도 전부 통과 (CI 순서 그대로).

## 9. Final Assessment

- **Functional Correctness: Acceptable** — 펜스·소유권·핀 검증이 촘촘하고 게이트 테스트가 고정한다.
  N-001은 진단 경로 결함으로 핵심 판정·적용 로직은 올바르다.
- **Runtime Stability: Needs Work** — N-001 수정 전까지 불완전 관측 + 깊은 체인에서
  타깃 크래시가 가능하다. 수정 후 Acceptable로 상향.
- **Data Integrity: Good** — 헬퍼는 타깃 메모리 QML `visible` 1비트 외에 상태를 쓰지 않고,
  파일 쓰기는 인젝터 소유(원자 rename)다.
- **Error Resilience: Good** — 타임아웃·단일 비행·마샬 슬롯·SEH·사후조건 확인이 겹겹이 있다.
- **Cross-platform Robustness: Good** — Windows x64 단일 대상을 전제로 MSVC·SDK를 고정하고,
  범위 밖은 다루지 않는다.
- **Test Confidence: Acceptable** — 6종 셀프테스트 + 게이트 + oracle + marshal 자가진단이 CI에 묶여 있다.
  본 감사 환경에서 실행하지 못한 점이 유일한 감점이며, N-001 회귀 케이스 추가로 보완한다.

**실제로 먼저 수정할 문제 1개:** N-001 (`describe_deepest` fit-or-stop).
N-002는 같은 수정분으로 함께 처리한다.

## 10. Remediation Status (2026-12-01)

- N-001: `describe_deepest`에 fit-or-stop 검사(`w < 0 || (size_t)w >= left` 시 중단) 추가.
  `left` 언더플로우와 범위 밖 쓰기가 구조적으로 불가능해졌다.
- N-002: `emit_report_json` 5곳에 잘림 검사(`at + n >= sizeof`) 추가. 잘리면 `RES_FENCE` 반환.
- 검증 (MinGW-w64 gcc 13.2.0, Strawberry portable — MSVC 아님):
  - `payload_selftest` (신규 깊은 체인 케이스 포함): `-Wall -Wextra` 경고 0, 실행 통과.
  - 구 코드 + 신규 케이스는 조용히 통과하므로(스택 카나리가 인접 대용량 버퍼 때문에 검출 불가),
    경계 산술을 Python 모델로 전수 검증했다(1~127자 × 깊이 0~24, 3,175조합):
    구 코드 1,276조합 이탈, 신 코드 0조합. 모델 스크립트는 임시 경로에만 두었다.
  - `session_lock_selftest`, `remote_load_selftest`: 빌드·실행 통과.
  - `sha_selftest`: 빌드 + `Get-FileHash` 오라클 일치 확인.
  - `injector.c` 전체 컴파일: 신규 코드 경고 0 (기존 `CreateRemoteThread` 캐스트 경고만 유지 —
    MSVC `/W3 /WX`에서 통과하던 기존 패턴).
  - `qtlive.c` (SEH 포함)·`walk/marshal` 셀프테스트·DLL 전체 빌드·`--test-gates`는
    MSVC에서만 가능하므로 CI(`build_native_reflow.ps1`)에서 확인해야 한다.
    Gap 2 변경분도 그때 함께 검증된다.
- Gap 1: 주입 직전 타깃 이미지 재확인(PID 재사용 펜스) 추가(`injector.c`).
  검증된 이름·핀 해시를 `OpenProcess` 직후 다시 대조하고, 불일치면 주입 없이 종료한다.
- Gap 2: 최상위 창 열거 상한 256 → 4096(`qtlive.c`, 정적 버퍼). 메인 창 1개 펜스는 유지된다.
- Gap 4: 진단 아티팩트(`REFLOW_APPLY_FILE`) 잘림 시 `{"truncated":true}` 명시(`injector.c`).
- Gap 3: 구현 완료. 중단 파일에 대상 세션 id를 기록하고 홀더는 자신의 세션·레거시
  내용(`restore-and-detach`)에만 detach한다 (`injector.c stop_for_session`,
  `state.rs write_stop_for_session`, `runtime.rs` 작성 2곳, `nudge` 잔재 세션 기상).
  구버전·수동 `--stop` 파일은 브로드캐스트로 계속 honored되어 양방향 호환된다.
  검증: `session_lock` 셀프테스트에 5케이스 추가(부재/자세션/타세션/레거시/개행) —
  MinGW 빌드·실행 통과. Rust `stop_file_carries_target_session` 통과.
  `watch-stop.request`(앱 수준 신호)는 공유가 남으며, 중지 의도라 무해한 범위로 문서에만 둔다.
- Runtime Stability 평가는 N-001 수정분 적용 기준으로 Acceptable 수준이나,
  MSVC 전체 빌드 확인 전이므로 본 문서 §9의 Needs Work 표기는 CI 통과 확인 후 갱신한다.
