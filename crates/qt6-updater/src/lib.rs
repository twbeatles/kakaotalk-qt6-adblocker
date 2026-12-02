//! 셀프 업데이트 헬퍼 (참조 저장소 `kakao-updater/src/lib.rs` 이식).
//!
//! 원본: `kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-updater/src/lib.rs` + `transaction.rs`,
//! 커밋 `87e697f`, MIT)
//! 변경점:
//! - 프로토콜 2는 설치 경로별 락 핸들 인계를 요구한다.
//! - 준비파일 환경변수: `QT6ADB_UPDATE_READY_FILE` (독립 이름).
//! - 로깅: `tracing` 대신 표준 에러 출력 (의존성 최소화).
//! - 교체/백업/복구 트랜잭션 로직은 동일.
//!
//! SOLID 배치 (SRP · DIP):
//! - [`error`]: 오류 분류. [`options`]: 교체 입력 묶음.
//! - [`hash`]: 무결성 대조. [`env`]: 자식 환경 살균.
//! - [`process`]: 프로세스 대기·이전 버전 재실행.
//! - [`backup`]: 백업 수명·복구. [`transaction`]: 원자 교체 트랜잭션.
//! - [`install`]: 검증된 스테이징의 교체 실행.
//! - [`readiness`]: 새 버전 준비 handshake.
//!
//! 기존 경로(`qt6_updater::X`, `crate::X`)는 그대로 둔다: 아래 `pub use`가
//! 공개·내부 API를 보존하므로 호출부 수정이 필요 없다.

pub mod backup;
pub mod env;
pub mod error;
pub(crate) mod hash;
pub mod install;
mod lock;
pub mod options;
pub mod process;
pub mod readiness;
mod transaction;

pub use transaction::{PreparedInstall, restore_previous_version};

pub const HELPER_PROTOCOL: &str = "qt6-adblocker-updater-protocol-3";
/// 헬퍼↔앱 준비 handshake 파일 경로를 전달하는 환경변수 (독립 이름).
pub const READY_FILE_ENV: &str = "QT6ADB_UPDATE_READY_FILE";

pub use backup::{
    backup_hash_path_for, backup_path_for, has_pending_install, recover_interrupted_swap,
};
pub(crate) use backup::{record_backup_hash, verify_backup_hash};
pub use env::{sanitize_command_env, should_strip_env_var};
pub use error::HelperError;
pub(crate) use hash::sha256_file;
pub use install::{discard_replacement, update_executable, update_executable_with};
pub use lock::{acquire_install_lock, verify_inherited_install_lock};
pub use options::UpdateOptions;
pub use process::{
    RELAUNCH_EARLY_EXIT_GRACE, is_process_alive, relaunch_previous, should_relaunch_previous,
    wait_for_process_exit,
};
pub use readiness::{READINESS_DWELL, signal_update_readiness_if_requested};
