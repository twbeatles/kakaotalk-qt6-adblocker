//! Bundled, hash-pinned Qt layout runtime. No Python installation is required.
//! The child restores its Qt change when stopped or when this process exits.
//!
//! SOLID 배치 (SRP · DIP · OCP):
//! - [`protocol`]: 내장 페이로드·프로토콜 대조 (빌드 산출물 동기화).
//! - [`state`]: 제어 상태 파일·비정상 종료 감지·잔재 정리 요청.
//! - [`diagnosis`]: 종료 보고·`runtime.log` 단서 추출.
//! - [`retry`]: 재시도 백오프 정책 (순수 상태, 시각 주입 테스트).
//! - [`runtime`]: 헬퍼 생명주기 (`ReflowRuntime`).
//!
//! 기존 경로(`crate::reflow::X`, `qt6_app::reflow::X`)는 그대로 둔다:
//! 아래 `pub use`가 공개 API를 보존하므로 호출부 수정이 필요 없다.

pub mod diagnosis;
pub mod protocol;
pub mod retry;
pub mod runtime;
pub mod state;

pub use diagnosis::{friendly_failure, main_content_absent};
pub use protocol::{REFLOW_PROTOCOL, bundled_helper_available};
pub use retry::{ABSENT_LIMIT, ABSENT_RECHECK, RETRY_DELAYS, RETRY_STABLE_RESET, ReflowRetry};
pub use runtime::{FORCED_CLOSE_WAIT, ImagePins, RESTORE_WAIT, ReflowRuntime};
pub use state::{
    CLEAN_FINAL_STATES, STATE_LOADER_REPLACED, confirm_restore, detect_unclean_shutdown,
    nudge_stale_helper_to_restore, prune_superseded_stale_state, settled_failure_for_generation,
    stale_target_pid, stop_requested, unclean_shutdown_info,
};
