//! `MutationSafetyGate`: 은닉 허용 여부를 가르는 최종 관문.
//!
//! I01~I10을 코드로 강제한다. 거부 이유는 진단 로그에 그대로 남긴다.

use qt6_core::Decision;

/// 게이트 입력 컨텍스트.
#[derive(Debug, Clone, Default)]
pub struct GateContext {
    /// 사용자가 `--apply`를 명시했는지.
    pub apply_flag: bool,
    /// 섀도우(관찰 전용) 실행인지.
    pub is_shadow: bool,
    /// 빌드 검증 통과 여부 (I02).
    pub build_verified: bool,
    /// PID·생성시각 일치 여부 (I03/I09).
    pub pid_verified: bool,
    /// UIA 단독 요소인지 (I05: 독립 HWND 없음).
    pub uia_only: bool,
    /// 관찰 불완전/타임아웃 여부 (I06).
    pub incomplete: bool,
    /// 충돌하는 뮤테이터(구버전 차단기 등) 감지 여부 (I15).
    pub conflicting_mutator: bool,
    /// 해당 지면의 respawn 차단기가 열린 상태인지 (I16).
    pub respawn_circuit_open: bool,
    /// 프로파일이 자동 변경을 허용하는지.
    ///
    /// `false` + 명시적 `--apply` 조합은 P3의 "검증된 빌드 + 사용자 승인"
    /// 경로로 허용되지만 감사 행에 `explicit-override`로 남는다.
    pub profile_allows_mutation: bool,
}

/// 게이트 판정.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateVerdict {
    Allow(i64),
    Deny(&'static str),
}

/// 안전 게이트 평가.
pub fn decide(decision: Decision, ctx: &GateContext) -> GateVerdict {
    // I15: 충돌 뮤테이터가 있으면 새 mutation 중단.
    if ctx.conflicting_mutator {
        return GateVerdict::Deny("ConflictNoTouch");
    }
    // I16: runaway 재등장 차단기.
    if ctx.respawn_circuit_open {
        return GateVerdict::Deny("RespawnCircuitOpen");
    }
    // I01: 기본 읽기 전용.
    if ctx.is_shadow || !ctx.apply_flag {
        return GateVerdict::Deny("DefaultReadOnly");
    }
    // I02: 미검증 빌드 무조작.
    if !ctx.build_verified {
        return GateVerdict::Deny("UnknownBuildNoTouch");
    }
    // I03/I09: PID 경계 + 핸들 재사용 펜스.
    if !ctx.pid_verified {
        return GateVerdict::Deny("ProcessBoundary");
    }
    // I05: UIA-only 무조작.
    if ctx.uia_only {
        return GateVerdict::Deny("UiaOnlyNoTouch");
    }
    // I06: 불완전 관찰 무조작.
    if ctx.incomplete {
        return GateVerdict::Deny("IncompleteNoTouch");
    }
    match decision {
        Decision::ConfirmedAd(hwnd) => GateVerdict::Allow(hwnd),
        Decision::Ignore => GateVerdict::Deny("NormalViewNoTouch"),
        Decision::ObserveOnly => GateVerdict::Deny("WeakSignalNoTouch"),
        Decision::Unsupported => GateVerdict::Deny("UnsupportedSurface"),
    }
}
