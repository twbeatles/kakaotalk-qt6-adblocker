//! 자가 점검 명령 (SRP: 준비 상태 보고만 담당).

use crate::cli::Cli;
use crate::runtime::load_profile;
use qt6_app::{config, update};

pub fn run_self_check(cli: &Cli) {
    let os = std::env::consts::OS;
    #[cfg(windows)]
    let startup_state = qt6_win32::startup_state_for_current_exe().as_str();
    #[cfg(not(windows))]
    let startup_state = "unsupported";
    let desktop = qt6_win32::ensure_default_desktop()
        .map(|_| "ok")
        .unwrap_or("unavailable");
    #[cfg(windows)]
    let targets = qt6_win32::find_pids_by_name("KakaoTalkUI.exe").len();
    #[cfg(not(windows))]
    let targets = 0usize;
    #[cfg(windows)]
    let reflow_bundled = qt6_app::reflow::bundled_helper_available();
    #[cfg(not(windows))]
    let reflow_bundled = false;
    let profile_status = load_profile(cli.profile.as_deref())
        .map(|p| format!("ok({})", p.profile_id))
        .unwrap_or_else(|e| e);
    let update_channel = if config::UPDATE_PUBLIC_KEY_B64.is_empty() {
        "unconfigured (signing key not issued)".to_string()
    } else {
        update::MANIFEST_URL.to_string()
    };
    // 업데이터 출처: 옆 폴더 사본·내장 사본·없음. 없으면 업데이트 설치 불가.
    let updater = {
        let exe = std::env::current_exe().unwrap_or_default();
        match update::helper_source(&exe) {
            update::UpdaterSource::Adjacent => "adjacent",
            update::UpdaterSource::Embedded => "embedded",
            update::UpdaterSource::Missing => "missing (update install unavailable)",
        }
    };

    if cli.json {
        println!(
            "{}",
            serde_json::json!({
                "os": os,
                "startup_state": startup_state,
                "desktop_binding": desktop,
                "target_processes": targets,
                "profile": profile_status,
                "app_version": config::VERSION,
                "update_channel": update_channel,
                "updater": updater,
                "rea": "NOT_RUN",
                "mode": "layout-default",
                "reflow_bundled": reflow_bundled,
            })
        );
    } else {
        println!("os: {os}");
        println!("startup: {startup_state}");
        println!("app_version: {}", config::VERSION);
        println!("desktop_binding: {desktop}");
        println!("target_processes(KakaoTalkUI.exe): {targets}");
        println!("profile: {profile_status}");
        println!("update_channel: {update_channel}");
        println!("updater: {updater}");
        println!("rea: NOT_RUN (runtime observation only)");
        println!("default_mode: layout-reflow; bundled_runtime: {reflow_bundled}");
    }
}
