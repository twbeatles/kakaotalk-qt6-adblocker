//! 트레이 "기록 지우고 종료" 마무리 (SRP: 종료 복원 뒤 흔적 정리만 담당).
//!
//! 복원이 확인된 경우에만 지운다: 복원을 확인하지 못했으면 복원 기록
//! (`restore_journal.json`·`reflow-runtime/`)이 다음 실행의 잔재 감지·복구
//! 근거이므로 하나도 지우지 않는다. 실행 파일은 건드리지 않는다.

use std::path::Path;

/// 폴더 정리 결과.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PurgeReport {
    pub removed: usize,
    /// 지우지 못한 항목 (이 프로세스가 쥔 잠금 파일 제외).
    pub kept: usize,
}

/// `dir` 안의 모든 항목을 지운다. 이 프로세스가 쥔 빈 잠금 파일(`*.lock`)은
/// 종료 전에 지울 수 없으므로 실패해도 세지 않는다. 마지막에 폴더 자체도
/// 지워 본다 (잠금 파일이 남으면 실패하고 그대로 둔다).
pub fn purge_dir_contents(dir: &Path) -> PurgeReport {
    let mut report = PurgeReport::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return report;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let result = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match result {
            Ok(()) => report.removed += 1,
            Err(_) if path.extension().is_some_and(|ext| ext == "lock") => {}
            Err(_) => report.kept += 1,
        }
    }
    let _ = std::fs::remove_dir(dir);
    report
}

/// 정리 결과 문구 (풍선 둘째 줄). 두 번째 값이 참이면 경고로 보인다.
pub fn purge_message(
    restored_ok: bool,
    startup_cleared: bool,
    report: Option<PurgeReport>,
) -> (String, bool) {
    if !restored_ok {
        return (
            "원래 화면 복원을 확인하지 못해 기록을 지우지 않았습니다. 카카오톡을 재시작한 뒤 다시 시도하세요"
                .to_string(),
            true,
        );
    }
    let report = report.unwrap_or_default();
    let mut message =
        "설정·로그·복원 기록과 자동 실행 등록을 지웠습니다. 프로그램 폴더를 지우면 제거가 끝납니다"
            .to_string();
    let mut warn = false;
    if report.kept > 0 {
        message.push_str(&format!(
            " · 사용 중인 파일 {}개는 남았습니다 (%APPDATA%\\KakaoTalkQt6AdBlocker)",
            report.kept
        ));
        warn = true;
    }
    if !startup_cleared {
        message.push_str(" · 자동 실행 해제 실패: 작업 관리자 [시작 앱]에서 끄세요");
        warn = true;
    }
    (message, warn)
}

/// 종료 복원 뒤 정리를 수행하고 결과 문구를 돌려준다.
/// 이 뒤로는 앱 로그를 쓰지 않는다 (지운 폴더를 다시 만들지 않게).
#[cfg(windows)]
pub fn finish_purge(paths: &qt6_app::config::RuntimePaths, restored_ok: bool) -> (String, bool) {
    if !restored_ok {
        return purge_message(false, false, None);
    }
    let startup_cleared = crate::commands::startup::unregister_login_startup().is_ok();
    let report = purge_dir_contents(&paths.appdata_dir);
    purge_message(true, startup_cleared, Some(report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purge_removes_files_and_folders() {
        let dir = std::env::temp_dir().join(format!("qt6adb-purge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("reflow-runtime")).unwrap();
        std::fs::write(dir.join("qt6_settings.json"), "{}").unwrap();
        std::fs::write(dir.join("reflow-runtime").join("state.json"), "{}").unwrap();
        let report = purge_dir_contents(&dir);
        assert_eq!(
            report,
            PurgeReport {
                removed: 2,
                kept: 0
            }
        );
        assert!(!dir.exists(), "빈 폴더도 지운다");
    }

    #[test]
    fn purge_of_missing_folder_is_a_no_op() {
        let dir = std::env::temp_dir().join("qt6adb-purge-missing-never-created");
        assert_eq!(purge_dir_contents(&dir), PurgeReport::default());
    }

    #[cfg(windows)]
    #[test]
    fn held_lock_files_are_expected_leftovers() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("qt6adb-purge-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(dir.join("watch-instance.lock"))
            .unwrap();
        std::fs::write(dir.join("qt6_adblock.log"), "x").unwrap();
        let report = purge_dir_contents(&dir);
        assert_eq!(
            report,
            PurgeReport {
                removed: 1,
                kept: 0
            }
        );
        drop(held);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unconfirmed_restore_keeps_everything() {
        let (message, warn) = purge_message(false, true, None);
        assert!(warn);
        assert!(message.contains("지우지 않았습니다"));
    }

    #[test]
    fn purge_message_reports_leftovers_and_startup_failure() {
        let (message, warn) = purge_message(true, true, Some(PurgeReport::default()));
        assert!(!warn);
        assert!(message.contains("지웠습니다"));
        let (message, warn) = purge_message(
            true,
            false,
            Some(PurgeReport {
                removed: 3,
                kept: 1,
            }),
        );
        assert!(warn);
        assert!(message.contains("1개는 남았습니다"));
        assert!(message.contains("자동 실행 해제 실패"));
    }
}
