//! 앱 설정·경로 (참조 저장소 `kakao-app/src/config/paths.rs` 이식).
//!
//! 원본: `D:\twbeatles-repos\kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-app/src/config/paths.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 버전은 Cargo 패키지 버전, 디렉토리·파일명은 독립 이름,
//! 업데이트 공개키는 미발급 상태(빈 문자열 → fail-closed).

use std::path::PathBuf;

/// Cargo 패키지 버전이 곧 앱 버전이다.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const APPDATA_DIRNAME: &str = "KakaoTalkQt6AdBlocker";
pub const SETTINGS_FILE: &str = "qt6_settings.json";
pub const PROFILES_FILE: &str = "profiles.json";
pub const LOG_FILE: &str = "qt6_adblock.log";
pub const JOURNAL_FILE: &str = "restore_journal.json";
/// 상주 감시기에 복원 후 종료를 요청하는 파일 (`--stop`·`--update`가 쓴다).
pub const WATCH_STOP_FILE: &str = "watch-stop.request";

/// 업데이트 매니페스트 서명 검증용 ed25519 공개키 (base64).
///
/// 릴리스 서명키의 공개 부분. 비어 있으면 `check_for_update`·`--update`는
/// fail-closed 로 거부된다. 비밀키는 리포지토리에 절대 포함하지 않는다
/// (`%USERPROFILE%\.qt6adb\update_signing.key`에 별도 보관).
pub const UPDATE_PUBLIC_KEY_B64: &str = "Xm80xOy4Z9ZwcpIBV+SKUqTzo4aP9h+pSGEj3Vttchs=";

#[derive(Debug, Clone)]
pub struct RuntimePaths {
    pub appdata_dir: PathBuf,
    pub settings_file: PathBuf,
    pub profiles_file: PathBuf,
    pub log_file: PathBuf,
    pub journal_file: PathBuf,
}

impl RuntimePaths {
    /// 상주 감시기 중지 요청 파일 경로.
    pub fn watch_stop_request(&self) -> PathBuf {
        self.appdata_dir.join(WATCH_STOP_FILE)
    }
}

pub fn runtime_paths() -> RuntimePaths {
    let appdata = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(".").join("AppData").join("Roaming"));
    let appdata_dir = appdata.join(APPDATA_DIRNAME);
    RuntimePaths {
        settings_file: appdata_dir.join(SETTINGS_FILE),
        profiles_file: appdata_dir.join(PROFILES_FILE),
        log_file: appdata_dir.join(LOG_FILE),
        journal_file: appdata_dir.join(JOURNAL_FILE),
        appdata_dir,
    }
}
