//! 섀도우 관찰 명령 (SRP: 변경 없는 관찰만 담당).

use qt6_core::LayoutProfile;

use crate::cli::Cli;
use crate::runtime::{discover_target_pid, exit_code_for, poll_rounds};

pub fn run_shadow(profile: &LayoutProfile, cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = profile;
        eprintln!("error: shadow observation requires Windows (Win32)");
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
        if qt6_win32::ensure_default_desktop().is_err() {
            eprintln!("warning: desktop binding unavailable, continuing");
        }
        let backend = RealWin32::new();
        let mut engine = Engine::new();
        engine.profile_rule = Some(profile.rules.bottom_banner.clone());
        engine.profile_allows_mutation = profile.allow_mutation;
        // 빌드 검증은 해시·서명 확인 후 true. 무조작이므로 보수적으로
        // 검증 실패해도 shadow는 계속한다 (관찰 전용).
        let build_verified = crate::runtime::verify_current_build(profile, pid);
        for round in 0..poll_rounds(cli) {
            let rows = engine.shadow(&backend, pid, build_verified);
            let confirmed = rows.iter().filter(|r| r.decision == "CONFIRMED_AD").count();
            let main_missing = engine.main_missing();
            if cli.json || round == 0 {
                println!(
                    "{}",
                    serde_json::json!({
                        "mode": "shadow",
                        "round": round,
                        "target_pid": pid,
                        "confirmed_ads": confirmed,
                        "mutations": 0,
                        "main_missing": main_missing,
                        "rows": rows,
                    })
                );
            } else {
                println!("round {round}: confirmed_ads={confirmed} mutations=0");
            }
            if round + 1 < poll_rounds(cli) {
                std::thread::sleep(std::time::Duration::from_millis(cli.interval_ms));
            }
        }
        let _ = backend;
    }
}
