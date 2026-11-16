//! 앱 설정·경로 (참조 저장소 `kakao-app/src/config/paths.rs` 이식).
//!
//! 원본: `kakaotalk-pc-adblock-py`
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
/// 상주 감시기가 종료 직전 남기는 복원 결과 (`--stop`·`--update`가 읽는다).
pub const WATCH_EXIT_FILE: &str = "watch-exit.result";

/// 업데이트 매니페스트 서명 검증용 ed25519 공개키 (base64).
///
/// 릴리스 서명키의 공개 부분. 비어 있으면 `check_for_update`·`--update`는
/// fail-closed 로 거부된다 (현재는 발행된 공개키가 내장되어 있다).
/// 비밀키는 리포지토리에 절대 포함하지 않는다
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

    /// 상주 감시기 종료 결과 파일 경로.
    pub fn watch_exit_result(&self) -> PathBuf {
        self.appdata_dir.join(WATCH_EXIT_FILE)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `APPDATA`는 프로세스 전역이라 직렬화한다. 종료 시 원래 값으로 복원해
    /// 다른 테스트에 영향을 주지 않는다.
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct EnvGuard {
        key: &'static str,
        previous: Option<String>,
    }

    impl EnvGuard {
        fn set(key: &'static str, value: &std::path::Path) -> Self {
            let previous = std::env::var(key).ok();
            // SAFETY: 호출자는 ENV_LOCK으로 직렬화한다.
            unsafe { std::env::set_var(key, value) };
            Self { key, previous }
        }

        fn remove(key: &'static str) -> Self {
            let previous = std::env::var(key).ok();
            // SAFETY: 호출자는 ENV_LOCK으로 직렬화한다.
            unsafe { std::env::remove_var(key) };
            Self { key, previous }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            // SAFETY: ENV_LOCK이 여전히 잡혀 있다.
            unsafe {
                match &self.previous {
                    Some(value) => std::env::set_var(self.key, value),
                    None => std::env::remove_var(self.key),
                }
            }
        }
    }

    #[test]
    fn runtime_paths_use_appdata_layout() {
        let _lock = ENV_LOCK.lock().unwrap();
        let root = std::env::temp_dir().join(format!(
            "qt6adb-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _guard = EnvGuard::set("APPDATA", &root);
        let paths = runtime_paths();
        let dir = root.join(APPDATA_DIRNAME);
        assert_eq!(paths.appdata_dir, dir);
        assert_eq!(paths.settings_file, dir.join(SETTINGS_FILE));
        assert_eq!(paths.profiles_file, dir.join(PROFILES_FILE));
        assert_eq!(paths.log_file, dir.join(LOG_FILE));
        assert_eq!(paths.journal_file, dir.join(JOURNAL_FILE));
        assert_eq!(
            paths.watch_stop_request(),
            dir.join(WATCH_STOP_FILE),
            "`--stop` 요청 파일은 앱 데이터 디렉터리 안에 있어야 한다"
        );
        assert_eq!(paths.watch_exit_result(), dir.join(WATCH_EXIT_FILE));
    }

    #[test]
    fn runtime_paths_fall_back_without_appdata() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _guard = EnvGuard::remove("APPDATA");
        let paths = runtime_paths();
        assert!(
            paths.appdata_dir.to_string_lossy().contains("Roaming"),
            "fallback keeps the Roaming layout: {}",
            paths.appdata_dir.display()
        );
        assert!(paths.appdata_dir.ends_with(APPDATA_DIRNAME));
    }
}
