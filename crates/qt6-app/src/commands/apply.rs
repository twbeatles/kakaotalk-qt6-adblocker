//! 단발 적용 명령 (SRP: 검증된 광고 1회 은닉만 담당).

use qt6_core::LayoutProfile;

use crate::cli::Cli;
use crate::runtime::{discover_target_pid, exit_code_for};

pub fn run_apply(profile: &LayoutProfile, cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = profile;
        eprintln!("error: apply requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_engine::Engine;
        use qt6_win32::RealWin32;
        let Some(pid) = discover_target_pid() else {
            eprintln!("error: KakaoTalkUI.exe not running");
            exit_code_for(6);
        };
        // I15: 설정 트랜잭션 직렬화. 5초 대기 후에도 못 잡으면 중단.
        let _config_guard = match qt6_win32::ConfigMutex::acquire() {
            Ok(g) => g,
            Err(_) => {
                eprintln!(
                    "error: configuration is busy (tray watcher holds it; stop the watcher first with --stop)"
                );
                exit_code_for(6);
            }
        };
        if !crate::runtime::verify_current_build(profile, pid) {
            eprintln!("error: unverified build (hash/signature/path mismatch) — no touch");
            exit_code_for(3);
        }
        if !profile.allow_mutation {
            eprintln!(
                "warning: profile allow_mutation=false; explicit --apply continues only for verified build"
            );
        }
        let _ = qt6_win32::ensure_default_desktop();
        let mut backend = RealWin32::new();
        let start = qt6_win32::process_start_time(pid).unwrap_or(0);
        let mut engine = Engine::new();
        engine.profile_rule = Some(profile.rules.bottom_banner.clone());
        engine.profile_allows_mutation = profile.allow_mutation;
        let paths = qt6_app::config::runtime_paths();
        engine.load_journal(&paths.journal_file);
        // I16: 이전 실행분이 같은 프로세스에서 다시 보이면 재등장 기록.
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let respawns = engine.detect_respawns(&backend, pid, start, now_ms);
        if engine.respawn_circuit_open {
            let _ = engine.save_journal(&paths.journal_file);
            println!(
                "{}",
                serde_json::json!({
                    "mode": "apply",
                    "hidden": [],
                    "mutations": 0,
                    "respawns_detected": respawns,
                    "stopped": "RespawnCircuitOpen: ad reappears on its own; mutation suspended",
                })
            );
            return;
        }
        // I15: 경쟁 뮤테이터 실행 중이면 새 mutation 중단.
        let conflicts = qt6_win32::find_conflicting_mutators(std::process::id());
        engine.conflicting_mutator = !conflicts.is_empty();
        let outcome = engine.apply(&mut backend, pid, start, true);
        let save_err = engine
            .save_journal(&paths.journal_file)
            .err()
            .map(|e| e.to_string());
        if save_err.is_some() {
            let rollback = engine.restore(&mut backend, pid, start);
            eprintln!("error: journal save failed; rollback attempted: {rollback:?}");
        }
        qt6_app::log::log_event(
            &paths.log_file,
            &format!(
                "apply pid={pid} mutations={} hidden={:?} denied={:?}",
                outcome.mutations, outcome.hidden, outcome.denied
            ),
        );
        println!(
            "{}",
            serde_json::json!({
                "mode": "apply",
                "hidden": outcome.hidden,
                "denied": outcome.denied.iter().map(|(h, r)| serde_json::json!({"hwnd": h, "reason": r})).collect::<Vec<_>>(),
                "mutations": outcome.mutations,
                "profile_override": outcome.profile_override,
                "respawns_detected": respawns,
                "conflicting_mutators": conflicts.iter().map(|(p, n)| serde_json::json!({"pid": p, "image": n})).collect::<Vec<_>>(),
                "journal": paths.journal_file,
                "journal_save_error": save_err,
                "note": "run --off or --restore-and-exit (or restart KakaoTalk) to restore",
            })
        );
        if save_err.is_some() {
            exit_code_for(5);
        }
        let _ = cli;
    }
}
