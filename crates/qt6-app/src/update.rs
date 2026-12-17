// 앱 측 업데이트 클라이언트: 서명 매니페스트 확인 → 다운로드·검증 → 헬퍼 실행.
//
// 원본: `kakaotalk-pc-adblock-py`
// (`rust/crates/kakao-app/src/updater.rs` + `updater/` 7모듈, 커밋 `87e697f`, MIT)
// 변경점: 업데이트 채널·아티팩트명·헬퍼명·User-Agent를 독립 이름으로 교체,
// 레거시(PyInstaller) URL 허용 제거, 공개키 미발급 fail-closed.

mod canonical;
mod error;
mod http;
mod manifest;
mod model;
mod staging;
mod version;

pub use canonical::{canonical_payload, canonical_payload_python};
pub use error::UpdateError;
pub use http::{check_for_update, download_and_verify, sha256_hex};
pub use manifest::{expected_artifact_url, is_valid_artifact_url, parse_and_verify_manifest};
pub use model::{MANIFEST_URL, RELEASE_DOWNLOAD_PREFIX, StagedUpdate, USER_AGENT, UpdateManifest};
#[cfg(windows)]
pub use staging::launch_pending_recovery;
pub use staging::{
    UpdaterSource, apply_update, discard_staged, embedded_updater_available, end_update,
    ensure_staged_helper, helper_source, launch_helper, prepare_update, relaunch_args_from,
    resolve_helper, stage_helper, sweep_stale_appdata_tmps, sweep_stale_install_temps,
    sweep_stale_staging, try_begin_update, unique_staging_path, unix_now, update_in_progress,
};
pub use version::{is_newer, version_tuple};
