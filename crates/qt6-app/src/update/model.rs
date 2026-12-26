//! 업데이트 채널 상수·타입 (참조 `updater/model.rs` 이식, 독립 채널).

use std::path::PathBuf;
use std::time::Duration;

/// 서명 매니페스트 위치 (독립 채널; 릴리스 게시 전에는 fail-closed).
pub const MANIFEST_URL: &str =
    "https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases/latest/download/update.json";
pub const USER_AGENT: &str = "KakaoTalkQt6AdBlocker-Updater";
pub const RELEASE_DOWNLOAD_PREFIX: &str =
    "https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases/download/";
pub const ARTIFACT_FILE_NAME: &str = "kakaotalk-qt6-adblocker.exe";
pub const HELPER_FILE_NAME: &str = "qt6-updater.exe";
pub(super) const MAX_MANIFEST_BYTES: usize = 64 * 1024;
pub(super) const MAX_ARTIFACT_BYTES: u64 = 512 * 1024 * 1024;
pub(super) const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
pub(super) const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(60);
pub(super) const HTTP_TOTAL_TIMEOUT: Duration = Duration::from_secs(90);
pub(super) static UPDATE_IN_PROGRESS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
pub(super) static STAGING_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `%TEMP%` 스테이징 이름의 앞부분. 만드는 쪽(`helper`·`launch`)과 청소하는
/// 쪽(`sweep`)이 공유해 한쪽만 바뀌는 일을 막는다 (ISSUE-041).
pub(super) const REPLACEMENT_PREFIX: &str = "kakaotalk-qt6-adblocker-update";
pub(super) const HELPER_PREFIX: &str = "qt6-updater";
/// 옆 폴더 업데이터의 사본.
pub(super) const HELPER_ADJACENT: &str = "helper";
/// 앱에 내장된 업데이터의 사본.
pub(super) const HELPER_EMBEDDED: &str = "embedded";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: String,
    pub tag: String,
    pub artifact_url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug)]
pub struct StagedUpdate {
    pub helper: PathBuf,
    pub current_exe: PathBuf,
    pub replacement: PathBuf,
    /// 다운로드 시 검증됐고 헬퍼가 교체 직전에 재확인한다.
    pub sha256: String,
    /// 헬퍼가 상속하는 배타적 설치 락 핸들.
    pub(super) install_lock: std::fs::File,
    /// 교체 후 이전 앱을 다시 실행할지. 실행 중이던 상주 감시기를 멈췄을
    /// 때만 `true`다 (상주가 없던 콘솔 `--update`는 다시 띄우지 않는다).
    pub relaunch: bool,
    /// 재실행 인스턴스에 넘길 플래그.
    pub relaunch_args: Vec<String>,
}
