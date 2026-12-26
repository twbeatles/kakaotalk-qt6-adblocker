//! 잔재 청소 (SRP: 오래된 스테이징·설치 임시본 제거만 담당).
//!
//! 사용 중인 파일은 건너뛰고, 24시간 이상 된 잔재와 외래 파일 구분을
//! 유지한다.

use std::path::Path;
use std::time::SystemTime;

use super::super::model::{HELPER_ADJACENT, HELPER_EMBEDDED, HELPER_PREFIX, REPLACEMENT_PREFIX};
use crate::exit_report::SIGNAL_TMP_MARKER;

/// 24시간 이상 된 스테이징 잔재를 치운다. 사용 중인 파일은 건너뛴다.
pub fn sweep_stale_staging() {
    sweep_stale_staging_in(&std::env::temp_dir());
}

/// 이 앱이 `%TEMP%`에 만드는 스테이징 이름인가.
fn is_staging_name(name: &str) -> bool {
    name.starts_with(&format!("{REPLACEMENT_PREFIX}_"))
        || [HELPER_ADJACENT, HELPER_EMBEDDED]
            .iter()
            .any(|kind| name.starts_with(&format!("{HELPER_PREFIX}_{kind}_")))
        || name.starts_with(".qt6adb-install-")
}

fn sweep_stale_staging_in(dir: &Path) {
    let entries = std::fs::read_dir(dir)
        .map(|r| r.collect::<Vec<_>>())
        .unwrap_or_default();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_staging_name(&name) {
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

/// 24시간 이상 된 원자 저장 잔재를 치운다.
///
/// `AppSettings::save`·`RestoreJournal::save`·리플로우 헬퍼 스테이징은
/// 임시파일 + rename으로 원자 저장한다. 쓰기와 rename 사이에 프로세스가
/// 죽으면 고아 tmp(`<stem>.tmp-<pid>-<seq>`, `helper-<pid>.tmp`)가 남는다.
/// 판독 경로는 고정 파일명만 보므로 잔재를 오독하지 않지만 쌓이면 litter가
/// 된다. 실행 중인 프로세스의 tmp는 시간 기준으로만 판단한다 (24시간을
/// 넘긴 tmp는 이미 고아다). 치운 파일 수를 돌려준다 (ISSUE-031).
pub fn sweep_stale_appdata_tmps(appdata: &Path) -> usize {
    // `reflow::state::control_dir_for`와 같은 디렉터리 (헬퍼 tmp용).
    sweep_stale_tmps_in(appdata) + sweep_stale_tmps_in(&appdata.join("reflow-runtime"))
}

/// 원자 저장 tmp 이름인가 (`<stem>.tmp-<pid>-<seq>`, `helper-<pid>.tmp`,
/// 중지·종료 신호의 `<stem>.signal-<pid>-<stamp>-<seq>.tmp`).
fn is_atomic_tmp(name: &str) -> bool {
    let numeric = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if let Some((_, rest)) = name.split_once(SIGNAL_TMP_MARKER) {
        return rest.strip_suffix(".tmp").is_some_and(|id| {
            let parts: Vec<&str> = id.split('-').collect();
            parts.len() == 3 && parts.into_iter().all(numeric)
        });
    }
    if let Some((_, rest)) = name.split_once(".tmp-") {
        let mut parts = rest.split('-');
        return match (parts.next(), parts.next(), parts.next()) {
            (Some(pid), Some(seq), None) => numeric(pid) && numeric(seq),
            _ => false,
        };
    }
    if let Some(rest) = name
        .strip_prefix("helper-")
        .and_then(|s| s.strip_suffix(".tmp"))
    {
        return numeric(rest);
    }
    false
}

fn sweep_stale_tmps_in(dir: &Path) -> usize {
    let entries = std::fs::read_dir(dir)
        .map(|r| r.collect::<Vec<_>>())
        .unwrap_or_default();
    let mut swept = 0;
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_atomic_tmp(&name) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .map(|d| d.as_secs() > 24 * 3600)
            .unwrap_or(false);
        if stale && std::fs::remove_file(entry.path()).is_ok() {
            swept += 1;
        }
    }
    swept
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
    use std::time::{Duration, UNIX_EPOCH};

    fn age_25_hours(path: &Path) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(25 * 3600))
            .unwrap();
    }

    /// 입력 조건: 실제 발급 함수로 만든 이름의 오래된 사본 3종, 새 사본,
    /// 오래된 다른 프로그램 파일. 기대 결과: 오래된 사본만 사라진다
    /// (ISSUE-041). 실제 `%TEMP%`는 청소하지 않는다.
    #[test]
    fn stale_staging_copies_are_swept_only_from_the_given_folder() {
        use super::super::helper::unique_staging_path;
        let dir = std::env::temp_dir().join(format!("qt6adb-staging-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let issue = |prefix: &str, kind: &str| {
            dir.join(unique_staging_path(prefix, kind).file_name().unwrap())
        };
        let stale = [
            issue(REPLACEMENT_PREFIX, "0.1.0"),
            issue(HELPER_PREFIX, HELPER_ADJACENT),
            issue(HELPER_PREFIX, HELPER_EMBEDDED),
        ];
        let fresh = issue(HELPER_PREFIX, HELPER_EMBEDDED);
        let foreign = dir.join("other-app_embedded_1_2.exe");
        for path in stale.iter().chain([&fresh, &foreign]) {
            std::fs::write(path, b"x").unwrap();
        }
        for path in stale.iter().chain([&foreign]) {
            age_25_hours(path);
        }
        sweep_stale_staging_in(&dir);
        for path in &stale {
            assert!(!path.exists(), "stale copy must be swept: {path:?}");
        }
        assert!(fresh.exists(), "fresh copy must survive");
        assert!(foreign.exists(), "foreign file must survive");
        let _ = std::fs::remove_dir_all(&dir);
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

    /// 입력 조건: 고아 tmp(25시간 전) 4종 + 신선한 tmp + 관리 파일(설정 본체·
    /// 손상 백업·중지 요청·최종 헬퍼 EXE). 기대 결과: 오래된 tmp 4개만
    /// 사라지고 나머지는 그대로이며 치운 수가 4이다 (ISSUE-031).
    #[test]
    fn sweep_stale_appdata_tmps_keeps_fresh_foreign_and_managed_files() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-appdata-sweep-{}-{stamp}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let control = dir.join("reflow-runtime");
        std::fs::create_dir_all(&control).unwrap();
        let stale_settings = dir.join("qt6_settings.tmp-999999-0");
        let stale_journal = dir.join("restore_journal.tmp-999999-1");
        let stale_helper = control.join("helper-999999.tmp");
        let stale_signal = dir.join("watch-stop.signal-999999-123-0.tmp");
        let fresh_signal = dir.join("watch-exit.signal-1-123-0.tmp");
        let fresh = dir.join("qt6_settings.tmp-1-2");
        let fresh_helper = control.join("helper-1.tmp");
        let managed = [
            dir.join("qt6_settings.json"),
            dir.join("qt6_settings.corrupt-1.bak"),
            dir.join("watch-stop.request"),
            control.join("qt-reflow-state.json"),
            control.join("qt6-reflow-abcdef1234567890.exe"),
        ];
        for path in [
            &stale_settings,
            &stale_journal,
            &stale_helper,
            &stale_signal,
            &fresh,
            &fresh_helper,
            &fresh_signal,
        ]
        .into_iter()
        .chain(managed.iter())
        {
            std::fs::write(path, b"x").unwrap();
        }
        // 고아 tmp만 25시간 전으로 되돌린다.
        let old = SystemTime::now() - Duration::from_secs(25 * 3600);
        for path in [
            &stale_settings,
            &stale_journal,
            &stale_helper,
            &stale_signal,
        ] {
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        assert_eq!(sweep_stale_appdata_tmps(&dir), 4);
        assert!(!stale_signal.exists(), "stale signal tmp must be swept");
        assert!(fresh_signal.exists(), "fresh signal tmp must survive");
        assert!(!stale_settings.exists(), "stale settings tmp must be swept");
        assert!(!stale_journal.exists(), "stale journal tmp must be swept");
        assert!(!stale_helper.exists(), "stale helper tmp must be swept");
        assert!(fresh.exists(), "fresh tmp must survive");
        assert!(fresh_helper.exists(), "fresh helper tmp must survive");
        for path in &managed {
            assert!(
                path.exists(),
                "managed file must survive: {}",
                path.display()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_tmp_name_matches_only_our_crash_residue() {
        assert!(is_atomic_tmp("qt6_settings.tmp-123-0"));
        assert!(is_atomic_tmp("restore_journal.tmp-999999-12"));
        assert!(is_atomic_tmp("helper-999999.tmp"));
        assert!(!is_atomic_tmp("qt6_settings.json"));
        assert!(!is_atomic_tmp("qt6_settings.corrupt-1.bak"));
        assert!(!is_atomic_tmp("qt6_settings.startup-pending.json"));
        assert!(!is_atomic_tmp("watch-stop.request"));
        assert!(!is_atomic_tmp("qt6-reflow-abcdef1234567890.exe"));
        assert!(!is_atomic_tmp("qt-reflow-state.json"));
        assert!(!is_atomic_tmp("helper-.tmp"));
        assert!(!is_atomic_tmp("x.tmp--1"));
        assert!(!is_atomic_tmp("x.tmp-1-2-3"));
        assert!(is_atomic_tmp("watch-exit.signal-12-345-6.tmp"));
        assert!(!is_atomic_tmp("watch-exit.signal-12-345.tmp"));
        assert!(!is_atomic_tmp("watch-exit.signal-12-345-6.bak"));
    }
}
