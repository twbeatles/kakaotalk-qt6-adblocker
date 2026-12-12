//! 자가 점검 명령 (SRP: 준비 상태 보고만 담당).

use std::path::Path;

use crate::cli::Cli;
use crate::runtime::load_profile;
use qt6_app::{config, update};

/// 읽기 전용 런타임 보고: 설정·저널·상태 파일을 바이트 단위로 바꾸지 않는다.
///
/// `AppSettings::load_existing`·`RestoreJournal::load`은 손상 시 격리 rename을
/// 수행하므로 자가 점검에서 쓰지 않는다. 여기서의 조회는 `prepare_generation`
/// 규칙과 무관한 순수 읽기이며, 정리(`prune_dead_entries`·
/// `retire_stale_generations`)를 절대 호출하지 않는다.
fn read_settings_status(appdata: &Path) -> serde_json::Value {
    let path = appdata.join(config::SETTINGS_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // 파일이 없으면 트레이는 손상 백업 유무에 따라 기본값으로
            // 시작한다. 판정만 읽고 격리·생성하지 않는다.
            return serde_json::json!({
                "state": "missing",
                "effective_blocking_enabled": !qt6_app::settings::has_corrupt_backup(&path),
            });
        }
        Err(_) => return serde_json::json!({"state": "unreadable"}),
    };
    match serde_json::from_slice::<qt6_app::settings::AppSettings>(&bytes) {
        Ok(settings) if settings.schema_version == qt6_app::settings::SETTINGS_SCHEMA_VERSION => {
            serde_json::json!({
                "state": "ok",
                "blocking_enabled": settings.blocking_enabled,
                "watch_on_startup": settings.watch_on_startup,
            })
        }
        _ => serde_json::json!({"state": "unreadable"}),
    }
}

/// 저널 항목 수의 순수 조회. 손상 시 격리하지 않고 `unreadable`로 보고한다.
fn read_journal_status(appdata: &Path) -> serde_json::Value {
    let path = appdata.join(config::JOURNAL_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return serde_json::json!({"state": "missing", "pending_entries": 0});
        }
        Err(_) => return serde_json::json!({"state": "unreadable"}),
    };
    let parsed: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(_) => return serde_json::json!({"state": "unreadable"}),
    };
    if parsed.get("schema_version").and_then(|v| v.as_u64())
        != Some(qt6_engine::journal::JOURNAL_SCHEMA_VERSION as u64)
    {
        return serde_json::json!({"state": "unreadable"});
    }
    let pending = parsed
        .get("entries")
        .and_then(|v| v.as_array())
        .map(|entries| {
            entries
                .iter()
                .filter(|e| !e.get("restored").and_then(|v| v.as_bool()).unwrap_or(false))
                .count()
        });
    match pending {
        Some(count) => serde_json::json!({"state": "ok", "pending_entries": count}),
        None => serde_json::json!({"state": "unreadable"}),
    }
}

/// 리플로우 잔재 상태의 순수 조회 (`unclean_shutdown_info`는 쓰기 없음).
#[cfg(windows)]
fn read_reflow_status(appdata: &Path) -> serde_json::Value {
    match qt6_app::reflow::unclean_shutdown_info(appdata) {
        None => serde_json::json!({"residue": false}),
        Some((session, status)) => serde_json::json!({
            "residue": true,
            "status": status,
            "session": session,
        }),
    }
}

#[cfg(not(windows))]
fn read_reflow_status(_appdata: &Path) -> serde_json::Value {
    serde_json::json!({"residue": false, "note": "unavailable on this platform"})
}

/// 첫 대상의 검증 판정 (상주 게이트와 같은 의미, 전체 경로 미포함).
///
/// 세부 재료(해시 일치·서명자 신뢰)는 `--inspect`와 같은 `inspect_build`에서
/// 가져오지만, `verified`는 상주가 적용 여부를 결정하는
/// `verify_current_build`(`TargetVerifier::verify`: 이름·서명·해시/신뢰 +
/// 프로세스 시작시각 확인)와 같은 값이다. 검사 수준 판정과 게이트 판정이
/// 엇갈리지 않게 한다 (ISSUE-024).
#[cfg(windows)]
fn read_target_status(profile: Option<&qt6_core::LayoutProfile>) -> serde_json::Value {
    let Some(pid) = crate::runtime::discover_target_pid() else {
        return serde_json::json!({"found": false});
    };
    let Some(profile) = profile else {
        return serde_json::json!({"found": true, "target_pid": pid, "verified": false,
            "note": "profile unavailable"});
    };
    let verification = crate::runtime::inspect_build(profile, pid);
    serde_json::json!({
        "found": true,
        "target_pid": pid,
        "exe_file_name": verification["exe_file_name"],
        "observed_sha256": verification["observed_sha256"],
        "hash_match": verification["hash_match"],
        "signer_trusted": verification["signer_trusted"],
        "verified": crate::runtime::verify_current_build(profile, pid),
        "process_start_known": qt6_win32::process_start_time(pid).is_some_and(|s| s != 0),
    })
}

#[cfg(not(windows))]
fn read_target_status(_profile: Option<&qt6_core::LayoutProfile>) -> serde_json::Value {
    serde_json::json!({"found": false, "note": "unavailable on this platform"})
}

fn runtime_report(appdata: &Path, profile: Option<&qt6_core::LayoutProfile>) -> serde_json::Value {
    serde_json::json!({
        "target": read_target_status(profile),
        "reflow": read_reflow_status(appdata),
        "settings": read_settings_status(appdata),
        "journal": read_journal_status(appdata),
    })
}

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
    let profile = load_profile(cli.profile.as_deref());
    let profile_status = profile
        .as_ref()
        .map(|p| format!("ok({})", p.profile_id))
        .unwrap_or_else(|e| e.clone());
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
    let runtime = runtime_report(&config::runtime_paths().appdata_dir, profile.as_ref().ok());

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
                "runtime": runtime,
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
        let target = &runtime["target"];
        if target["found"].as_bool().unwrap_or(false) {
            println!(
                "runtime_target: pid={} verified={} hash_match={} signer_trusted={}",
                target["target_pid"],
                target["verified"],
                target["hash_match"],
                target["signer_trusted"],
            );
        } else {
            println!("runtime_target: NOT_FOUND (KakaoTalkUI.exe not running?)");
        }
        let reflow = &runtime["reflow"];
        if reflow["residue"].as_bool().unwrap_or(false) {
            println!(
                "runtime_reflow: residue status={}",
                reflow["status"].as_str().unwrap_or("?"),
            );
        } else {
            println!("runtime_reflow: clean (no residue)");
        }
        let settings = &runtime["settings"];
        match settings["state"].as_str().unwrap_or("unreadable") {
            "ok" => println!(
                "runtime_settings: ok blocking={} startup={}",
                settings["blocking_enabled"], settings["watch_on_startup"],
            ),
            "missing" => println!(
                "runtime_settings: missing (starts with blocking={})",
                settings["effective_blocking_enabled"],
            ),
            other => println!("runtime_settings: {other}"),
        }
        let journal = &runtime["journal"];
        match journal["state"].as_str().unwrap_or("unreadable") {
            "ok" => println!("runtime_journal: ok pending={}", journal["pending_entries"],),
            other => println!("runtime_journal: {other}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_appdata(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-selfcheck-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn snapshot(dir: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                if path.is_file() {
                    out.push((path.clone(), std::fs::read(&path).unwrap_or_default()));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn runtime_report_covers_settings_and_journal_states() {
        // 정상 설정 + 빈 저널.
        let dir = fixture_appdata("ok");
        std::fs::write(
            dir.join(config::SETTINGS_FILE),
            serde_json::json!({"schema_version": 1, "watch_on_startup": true, "blocking_enabled": false}).to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join(config::JOURNAL_FILE),
            serde_json::json!({"schema_version": 1, "entries": [], "respawn_hits_ms": []})
                .to_string(),
        )
        .unwrap();
        let before = snapshot(&dir);
        let report = runtime_report(&dir, None);
        assert_eq!(report["settings"]["state"], "ok");
        assert_eq!(report["settings"]["blocking_enabled"], false);
        assert_eq!(report["settings"]["watch_on_startup"], true);
        assert_eq!(report["journal"]["state"], "ok");
        assert_eq!(report["journal"]["pending_entries"], 0);
        assert_eq!(
            snapshot(&dir),
            before,
            "runtime 조회는 파일을 바꾸지 않는다"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // 손상 설정 + 항목 있는 저널: 격리 없이 unreadable/개수 보고.
        let dir = fixture_appdata("mixed");
        std::fs::write(dir.join(config::SETTINGS_FILE), b"{not json").unwrap();
        std::fs::write(
            dir.join(config::JOURNAL_FILE),
            serde_json::json!({"schema_version": 1,
                "entries": [
                    {"hwnd": 1, "pid": 2, "process_start": 3, "class_name": "C",
                     "was_visible": true, "hidden_at_ms": 4, "restored": false},
                    {"hwnd": 5, "pid": 6, "process_start": 7, "class_name": "C",
                     "was_visible": true, "hidden_at_ms": 8, "restored": true},
                ],
                "respawn_hits_ms": []})
            .to_string(),
        )
        .unwrap();
        let before = snapshot(&dir);
        let report = runtime_report(&dir, None);
        assert_eq!(report["settings"]["state"], "unreadable");
        assert_eq!(report["journal"]["state"], "ok");
        assert_eq!(report["journal"]["pending_entries"], 1);
        assert_eq!(snapshot(&dir), before, "손상 파일도 격리하지 않는다");
        // 격리 백업이 생기지 않았는지 확인한다.
        assert!(
            std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .all(|e| !e.file_name().to_string_lossy().contains("corrupt")),
            "self-check must not quarantine"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_settings_reports_effective_default() {
        // 설정 파일이 없으면 트레이 시작 기본값을 함께 보고한다.
        let dir = fixture_appdata("missing");
        let report = runtime_report(&dir, None);
        assert_eq!(report["settings"]["state"], "missing");
        assert_eq!(report["settings"]["effective_blocking_enabled"], true);
        // 손상 격리 백업이 있으면 관찰 모드 시작이 기본값이다.
        std::fs::write(dir.join("qt6_settings.corrupt-1.bak"), b"{}").unwrap();
        let report = runtime_report(&dir, None);
        assert_eq!(report["settings"]["state"], "missing");
        assert_eq!(report["settings"]["effective_blocking_enabled"], false);
        assert!(
            dir.join("qt6_settings.corrupt-1.bak").is_file(),
            "probe must not touch the backup"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn runtime_report_has_no_user_paths() {
        let dir = fixture_appdata("pii");
        let report = runtime_report(&dir, None).to_string();
        assert!(!report.contains("C:\\Users"), "report: {report}");
        assert!(!report.contains("C:/"), "report: {report}");
        assert!(!report.contains("Users\\"), "report: {report}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(windows)]
    fn runtime_report_marks_reflow_residue() {
        let dir = fixture_appdata("reflow");
        let control = dir.join("reflow-runtime");
        std::fs::create_dir_all(&control).unwrap();
        std::fs::write(
            control.join("qt-reflow-state.json"),
            serde_json::json!({"session_id": "s-1", "status": "APPLIED_EXPERIMENT"}).to_string(),
        )
        .unwrap();
        let report = runtime_report(&dir, None);
        assert_eq!(report["reflow"]["residue"], true);
        assert_eq!(report["reflow"]["status"], "APPLIED_EXPERIMENT");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
