//! 스테이징·헬퍼 실행 (참조 `updater/staging.rs` 이식).
//!
//! 변경점: 헬퍼명 `qt6-updater.exe`, 스테이징 접두사 독립명,
//! 재실행 인자 전달 없음: 이전 실행의 플래그(`--apply`, `--no-reflow` 등)를
//! 계승하지 않는다. 교체 후 재실행은 실행 중이던 상주를 멈췄을 때만 하며
//! (`StagedUpdate::relaunch` → 헬퍼 `--no-relaunch`), 새 버전은 인자 없는
//! 기본 실행(트레이 상주)으로 뜨고, 차단 여부는 설정에 저장된 사용자
//! 의도(`blocking_enabled`)를 따른다.
//!
//! SOLID 배치 (SRP · DIP):
//! - [`lock`]: 전역 단일 비행·프로세스 간 락.
//! - [`sweep`]: 잔재 청소. [`helper`]: 경로 발급·헬퍼 해석·검증.
//! - [`launch`]: 스테이징 조립·헬퍼 실행 (순서만 담당).
//!
//! 기존 경로(`update::staging::X`, `update::X` 재수출)는 그대로 둔다:
//! 아래 `pub use`가 공개 API를 보존하므로 호출부 수정이 필요 없다.

pub mod helper;
pub mod launch;
pub mod lock;
pub mod sweep;

pub use helper::{
    UpdaterSource, embedded_updater_available, ensure_staged_helper, helper_source,
    relaunch_args_from, resolve_helper, stage_helper, unique_staging_path, unix_now,
};
#[cfg(windows)]
pub use launch::launch_pending_recovery;
pub use launch::{apply_update, discard_staged, launch_helper, prepare_update};
pub use lock::{end_update, try_begin_update, update_in_progress};
pub use sweep::{sweep_stale_appdata_tmps, sweep_stale_install_temps, sweep_stale_staging};
