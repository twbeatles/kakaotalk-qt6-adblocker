//! 잔재 청소 (SRP: 오래된 스테이징·설치 임시본 제거만 담당).
//!
//! 사용 중인 파일은 건너뛰고, 24시간 이상 된 잔재와 외래 파일 구분을
//! 유지한다.

use std::path::Path;
use std::time::SystemTime;

/// 24시간 이상 된 스테이징 잔재를 치운다. 사용 중인 파일은 건너뛴다.
pub fn sweep_stale_staging() {
    let dir = std::env::temp_dir();
    let entries = std::fs::read_dir(&dir)
        .map(|r| r.collect::<Vec<_>>())
        .unwrap_or_default();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_ours = name.starts_with("kakaotalk-qt6-adblocker-update_")
            || name.starts_with("qt6-updater_helper_")
            || name.starts_with(".qt6adb-install-");
        if !is_ours {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .map(|d| d.as_secs() > 24 * 3600)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// 24시간 이상 된 설치 임시본(`.qt6adb-install-*.tmp`)을 치운다.
/// 프로세스 kill로 `PendingFile` Drop이 실행되지 않은 잔재용이다.
/// `%TEMP%`가 아닌 실행 파일 옆 폴더를 대상으로 한다.
pub fn sweep_stale_install_temps(dir: &Path) {
    let entries = std::fs::read_dir(dir)
        .map(|r| r.collect::<Vec<_>>())
        .unwrap_or_default();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with(".qt6adb-install-") && name.ends_with(".tmp")) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .map(|d| d.as_secs() > 24 * 3600)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_stale_staging_never_panics() {
        sweep_stale_staging();
    }

    #[test]
    fn sweep_stale_install_temps_keeps_fresh_and_foreign() {
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("qt6adb_install_sweep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stale = dir.join(".qt6adb-install-1-2.tmp");
        let fresh = dir.join(".qt6adb-install-3-4.tmp");
        let foreign = dir.join("app.exe.old");
        std::fs::write(&stale, b"x").unwrap();
        std::fs::write(&fresh, b"x").unwrap();
        std::fs::write(&foreign, b"x").unwrap();
        // 25시간 전으로 되돌린다.
        let old = SystemTime::now() - Duration::from_secs(25 * 3600);
        std::fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(old)
            .unwrap();
        sweep_stale_install_temps(&dir);
        assert!(!stale.exists(), "stale install temp must be swept");
        assert!(fresh.exists(), "fresh install temp must survive");
        assert!(foreign.exists(), "foreign files must survive");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
