//! 교체 옵션 (SRP: `update_executable_with`의 입력 묶음만 담당).

/// 교체 옵션. `expected_sha256`은 다운로드 시 검증된 해시를 헬퍼가
/// 교체 직전에 재확인한다 (스테이징 대기 중 변조 방지).
#[derive(Debug, Clone, Default)]
pub struct UpdateOptions {
    pub relaunch: bool,
    pub relaunch_args: Vec<String>,
    pub expected_sha256: Option<String>,
    /// None이면 준비 handshake 없이 단순 실행한다.
    pub readiness_timeout: Option<std::time::Duration>,
}
