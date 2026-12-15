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
        let (_config_guard, config_scope) = match qt6_win32::ConfigMutex::acquire_cross_session() {
            Ok(pair) => pair,
            Err(_) => {
                eprintln!(
                    "error: configuration is busy (tray watcher holds it; stop the watcher first with --stop)"
                );
                exit_code_for(6);
            }
        };
        // 검증과 적용이 같은 세대를 보게 관측 1회로 고정한다 (ISSUE-029):
        // `start`를 다시 조회하지 않고 스냅샷 값을 공유한다.
        let observed: Option<crate::runtime::ObservedTarget> =
            crate::runtime::observe_target_for_verify(pid);
        let verified = observed
            .as_ref()
            .is_some_and(|snapshot| crate::runtime::verify_observed_build(profile, pid, snapshot));
        if !verified {
            // 지문을 남긴다: 새 릴리스의 핀 후보 (`docs/PROFILE_UPDATE.md` 참조).
            if let Some(fingerprint) = crate::runtime::observe_build(pid) {
                qt6_app::log::log_event(
                    &qt6_app::config::runtime_paths().log_file,
                    &format!(
                        "unverified build pid={pid}: {} — no touch",
                        crate::runtime::describe_observed(&fingerprint)
                    ),
                );
            }
            eprintln!("error: unverified build (hash/signature/path mismatch) — no touch");
            exit_code_for(3);
        }
        let observed = observed.expect("verified target is observed");
        if !profile.allow_mutation {
            eprintln!(
                "warning: profile allow_mutation=false; explicit --apply continues only for verified build"
            );
        }
        let _ = qt6_win32::ensure_default_desktop();
        let mut backend = RealWin32::new();
        // 검증에 쓴 같은 세대의 시작시각을 공유한다 (재조회 금지).
        let start = observed.process_start;
        let mut engine = Engine::new();
        engine.profile_rule = Some(profile.rules.bottom_banner.clone());
        engine.profile_allows_mutation = profile.allow_mutation;
        let paths = qt6_app::config::runtime_paths();
        if config_scope == qt6_win32::MutexScope::Local {
            qt6_app::log::log_event(
                &paths.log_file,
                "apply: config guard is session-local only (Global unavailable)",
            );
        }
        if let Err(error) = engine.load_journal(&paths.journal_file) {
            eprintln!("error: could not read the restore journal: {error}");
            exit_code_for(5);
        }
        // 구세대 정리: 이전 프로세스가 남긴 미복원 항목을 적용 전에 닫는다.
        // 정리하지 않으면 PID·HWND 재사용 시 현 세대의 은닉이 구세대 항목에
        // 묶여 이후 복원이 영구히 건너뛰어진다.
        let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
        let retired = engine.prepare_generation(pid, start, live.as_ref());
        if !retired.is_empty() {
            qt6_app::log::log_event(
                &paths.log_file,
                &format!(
                    "apply: retired {} stale journal entries before apply",
                    retired.len()
                ),
            );
        }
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
        let save_err = match outcome.journal_error {
            None if outcome.mutations == 0 => engine
                .save_journal(&paths.journal_file)
                .err()
                .map(|error| error.to_string()),
            error => error,
        };
        if save_err.is_some() {
            eprintln!("error: journal save failed; unapplied changes were skipped");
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
                "retired_stale": retired.len(),
                "conflicting_mutators": conflicts.iter().map(|(p, n)| serde_json::json!({"pid": p, "image": n})).collect::<Vec<_>>(),
                "journal": qt6_app::config::JOURNAL_FILE,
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
