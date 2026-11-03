//! 복원 명령 (SRP: 저널 복원만 담당).

use qt6_core::LayoutProfile;

use crate::cli::Cli;
use crate::runtime::{discover_target_pid, exit_code_for};

pub fn run_restore(profile: &LayoutProfile, cli: &Cli, exit_after: bool) {
    #[cfg(not(windows))]
    {
        let _ = (profile, exit_after);
        eprintln!("error: restore requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_engine::Engine;
        use qt6_win32::RealWin32;
        let _ = profile;
        let mut backend = RealWin32::new();
        let mut engine = Engine::new();
        let paths = qt6_app::config::runtime_paths();
        let (journal, loaded) = {
            let (j, ok) = qt6_engine::RestoreJournal::load(&paths.journal_file);
            (j, ok)
        };
        engine.journal = journal;
        let (current_pid, current_start) = match discover_target_pid() {
            Some(pid) => (pid, qt6_win32::process_start_time(pid).unwrap_or(0)),
            None => (0, 0),
        };
        // 죽은 소유자 항목 정리: 영원히 복원 불가하므로 복원 시도 전에
        // AlreadyGone으로 종료한다. 열거 실패(None)면 오판 방지로 건너뛴다.
        let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
        // 구세대 퇴역: 상주 경로와 같은 기준으로 닫아, 단발 복원 반복 시
        // 같은 NotOwned 항목이 다시 저장·재보고되며 저널이 커지는 것을 막는다.
        let mut records = prepare_restore_journal(
            &mut engine.journal,
            current_pid,
            current_start,
            live.as_ref(),
        );
        records.extend(engine.restore(&mut backend, current_pid, current_start));
        let save_err = engine
            .save_journal(&paths.journal_file)
            .err()
            .map(|e| e.to_string());
        qt6_app::log::log_event(
            &qt6_app::config::runtime_paths().log_file,
            &format!("restore records={}", records.len()),
        );
        let failed = records
            .iter()
            .filter(|r| r.status == qt6_engine::RestoreStatus::Failed)
            .count();
        if cli.json {
            println!(
                "{}",
                serde_json::json!({
                    "mode": if exit_after { "restore-and-exit" } else { "off" },
                    "journal_loaded": loaded,
                    "journal": paths.journal_file,
                    "records": records,
                    "journal_save_error": save_err,
                })
            );
        } else if records.is_empty() {
            println!("nothing to restore (journal empty or target not running).");
        } else {
            for r in &records {
                println!("hwnd={} {:?}: {}", r.hwnd, r.status, r.detail);
            }
        }
        // R05: 복원 실패가 있으면 종료 코드 5.
        if exit_after {
            std::process::exit(if failed > 0 || save_err.is_some() {
                5
            } else {
                0
            });
        } else if failed > 0 || save_err.is_some() {
            exit_code_for(5);
        }
    }
}

#[cfg(windows)]
fn prepare_restore_journal(
    journal: &mut qt6_engine::RestoreJournal,
    pid: u32,
    start: u64,
    live: Option<&std::collections::HashSet<i64>>,
) -> Vec<qt6_engine::RestoreRecord> {
    let mut records = live
        .map(|pids| journal.prune_dead_entries(pid, pids))
        .unwrap_or_default();
    // Missing/unknown target identity is not evidence of a new generation.
    if pid != 0 && start != 0 {
        records.extend(journal.retire_stale_generations(pid, start));
    }
    records
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn unknown_target_keeps_recovery_records_until_identity_is_known() {
        for (pid, start) in [(0, 0), (42, 0)] {
            let mut journal = qt6_engine::RestoreJournal::new();
            journal.record_hide(77, 42, 123, "Qt6QWindowIcon", true, 1);
            assert!(prepare_restore_journal(&mut journal, pid, start, None).is_empty());
            assert_eq!(journal.pending().len(), 1);
        }
        let mut journal = qt6_engine::RestoreJournal::new();
        journal.record_hide(77, 42, 123, "Qt6QWindowIcon", true, 1);
        let empty = std::collections::HashSet::new();
        assert_eq!(
            prepare_restore_journal(&mut journal, 0, 0, Some(&empty))[0].status,
            qt6_engine::RestoreStatus::AlreadyGone
        );
        assert!(journal.pending().is_empty());
    }
}
