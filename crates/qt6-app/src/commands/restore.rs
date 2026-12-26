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
        // 리플로우 잔재 확인: 헬퍼가 kill돼 Loader가 숨겨진 채 남았을 수
        // 있으므로, 레거시 저널과 별도로 `--stop`과 같은 기준으로 보고한다.
        let mut reflow_state: Option<String> = None;
        let mut reflow_session: Option<String> = None;
        if let Some((stale_session, stale_status)) =
            qt6_app::reflow::unclean_shutdown_info(&paths.appdata_dir)
        {
            // --json 출력은 stdout에 JSON만 두기 위해 안내는 로그에만 남긴다.
            if !cli.json {
                println!(
                    "restore: previous session ended without restore (session {stale_session} status {stale_status}); asking stale helper to detach"
                );
            }
            qt6_app::log::log_event(
                &paths.log_file,
                &format!(
                    "restore found stale reflow state: session {stale_session} status {stale_status}"
                ),
            );
            qt6_app::reflow::nudge_stale_helper_to_restore(
                &paths.appdata_dir,
                std::time::Duration::from_secs(5),
            );
            if let Some((session, status)) =
                qt6_app::reflow::unclean_shutdown_info(&paths.appdata_dir)
            {
                reflow_state = Some(status);
                reflow_session = Some(session);
            }
        }
        let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
        if reflow_state.is_some()
            && qt6_app::reflow::prune_superseded_stale_state(&paths.appdata_dir, live.as_ref())
        {
            reflow_state = None;
            reflow_session = None;
        }
        let reflow_unclean = reflow_state.is_some();
        let loaded = match engine.load_journal(&paths.journal_file) {
            Ok(loaded) => loaded,
            Err(error) => {
                if cli.json {
                    println!(
                        "{}",
                        serde_json::json!({
                            "mode": if exit_after { "restore-and-exit" } else { "off" },
                            "journal_loaded": false,
                            "journal": qt6_app::config::JOURNAL_FILE,
                            "journal_load_error": error.to_string(),
                            "reflow_state": reflow_state,
                            "reflow_session": reflow_session,
                        })
                    );
                } else {
                    eprintln!("restore: 복원 기록을 읽지 못했습니다: {error}");
                }
                exit_code_for(5);
            }
        };
        let (current_pid, current_start) = match discover_target_pid() {
            Some(pid) => (pid, qt6_win32::process_start_time(pid).unwrap_or(0)),
            None => (0, 0),
        };
        // 죽은 소유자 항목 정리: 영원히 복원 불가하므로 복원 시도 전에
        // AlreadyGone으로 종료한다. 열거 실패(None)면 오판 방지로 건너뛴다.
        // 구세대 퇴역: 상주 경로와 같은 기준으로 닫아, 단발 복원 반복 시
        // 같은 NotOwned 항목이 다시 저장·재보고되며 저널이 커지는 것을 막는다.
        let mut records = engine.prepare_generation(current_pid, current_start, live.as_ref());
        records.extend(engine.restore(&mut backend, current_pid, current_start));
        // 살아 있는 다른 카카오톡의 기록은 남겨 두었으므로 성공이 아니다.
        let unresolved = engine.journal.unresolved_for(current_pid, current_start);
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
                    "journal": qt6_app::config::JOURNAL_FILE,
                    "records": records,
                    "unresolved_records": unresolved,
                    "journal_save_error": save_err,
                    "reflow_state": reflow_state,
                    "reflow_session": reflow_session,
                })
            );
        } else if records.is_empty() {
            // 잔재가 있으면 "nothing to restore"는 오보다: 아래 재시작 안내가
            // 대신 나간다 (`--stop` 미확인 보고와 같은 취급).
            if !reflow_unclean {
                println!("nothing to restore (journal empty or target not running).");
            }
        } else {
            for r in &records {
                println!("hwnd={} {:?}: {}", r.hwnd, r.status, r.detail);
            }
        }
        if unresolved > 0 {
            eprintln!(
                "restore: 현재 관리 대상이 아닌 카카오톡의 숨긴 창 {unresolved}개를 복원하지 못했습니다. 그 카카오톡을 재시작하면 원래 화면으로 돌아갑니다"
            );
        }
        // R05: 복원 실패가 있으면 종료 코드 5. 리플로우 미확인도 `--stop`
        // 미확인 보고와 같이 5로 끝내고 재시작을 안내한다 (양쪽 종료 경로).
        if reflow_unclean {
            eprintln!(
                "restore: 리플로우 복원을 확인하지 못했습니다. 카카오톡을 재시작하면 원래 화면으로 돌아갑니다 (로그: {})",
                paths.log_file.display()
            );
        }
        if exit_after {
            std::process::exit(
                if restore_failed(failed + unresolved, &save_err, reflow_unclean) {
                    5
                } else {
                    0
                },
            );
        } else if restore_failed(failed + unresolved, &save_err, reflow_unclean) {
            exit_code_for(5);
        }
    }
}

/// 종료 코드 판정: 저널 실패·저장 실패·리플로우 미확인 중 하나라도 있으면 5.
/// `--off`와 `--restore-and-exit` 양쪽 종료 경로가 공유한다.
#[cfg(windows)]
fn restore_failed(failed: usize, save_err: &Option<String>, reflow_unclean: bool) -> bool {
    failed > 0 || save_err.is_some() || reflow_unclean
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn unknown_target_keeps_recovery_records_until_identity_is_known() {
        for (pid, start) in [(0, 0), (42, 0)] {
            let mut engine = qt6_engine::Engine::new();
            engine
                .journal
                .record_hide(77, 42, 123, "Qt6QWindowIcon", true, 1);
            assert!(engine.prepare_generation(pid, start, None).is_empty());
            assert_eq!(engine.journal.pending().len(), 1);
        }
        let mut engine = qt6_engine::Engine::new();
        engine
            .journal
            .record_hide(77, 42, 123, "Qt6QWindowIcon", true, 1);
        let empty = std::collections::HashSet::new();
        assert_eq!(
            engine.prepare_generation(0, 0, Some(&empty))[0].status,
            qt6_engine::RestoreStatus::AlreadyGone
        );
        assert!(engine.journal.pending().is_empty());
    }

    #[test]
    fn reflow_residue_forces_exit_code_5_without_journal_failure() {
        // 잔재가 없으면 기존 판정 그대로 (성공 0).
        assert!(!restore_failed(0, &None, false));
        // 잔재가 있으면 저널이 비어도 5 (`--stop` 미확인 보고와 동일).
        assert!(restore_failed(0, &None, true));
        // 저널 실패·저장 실패는 잔재와 무관하게 5.
        assert!(restore_failed(1, &None, false));
        assert!(restore_failed(0, &Some("save failed".to_string()), false));
        assert!(restore_failed(0, &Some("save failed".to_string()), true));
    }
}
