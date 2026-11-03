//! 헬퍼 오류 타입 (SRP: 교체·복구 실패의 분류만 담당).
//!
//! 호출자는 변형으로 복구 가능 여부를 판정한다 (`is_missing_backup`,
//! `is_lock_related`, `should_relaunch_previous`).

#[derive(Debug, thiserror::Error)]
pub enum HelperError {
    #[error("현재 실행 파일이 존재하지 않습니다: {0}")]
    CurrentMissing(std::path::PathBuf),
    #[error("새 업데이트 파일이 존재하지 않습니다: {0}")]
    ReplacementMissing(std::path::PathBuf),
    #[error("새 업데이트 파일 크기가 0입니다: {0}")]
    ReplacementEmpty(std::path::PathBuf),
    #[error("상위 프로세스({0}) 대기 시간 초과")]
    WaitTimeout(u32),
    #[error("백업 생성 실패: {0}")]
    BackupFailed(String),
    #[error("실행 파일 교체 실패: {0}")]
    ReplaceFailed(String),
    #[error("새 버전 실행 실패: {0}")]
    RelaunchFailed(String),
    #[error("롤백 실패: {0}")]
    RollbackFailed(String),
    #[error("새 업데이트 파일 해시가 일치하지 않습니다: {0}")]
    ReplacementHashMismatch(String),
}

impl HelperError {
    pub fn is_missing_backup(&self) -> bool {
        matches!(self, HelperError::RollbackFailed(msg) if msg.contains("usable backup missing"))
    }

    pub fn is_lock_related(&self) -> bool {
        if self.is_missing_backup() {
            return false;
        }
        matches!(
            self,
            HelperError::WaitTimeout(_)
                | HelperError::BackupFailed(_)
                | HelperError::ReplaceFailed(_)
                | HelperError::RollbackFailed(_)
        )
    }
}
