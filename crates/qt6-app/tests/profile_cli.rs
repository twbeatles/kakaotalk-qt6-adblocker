use std::process::Command;

fn cli() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kakaotalk-qt6-adblocker"));
    // Temp is outside the checkout, as with shortcuts and login startup.
    cmd.current_dir(std::env::temp_dir());
    cmd
}

fn cli_with_appdata() -> (Command, std::path::PathBuf) {
    let appdata = std::env::temp_dir().join(format!(
        "qt6adb-stop-{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let mut cmd = cli();
    cmd.env("APPDATA", &appdata);
    (cmd, appdata)
}

#[test]
fn self_check_runtime_reports_fixtures_without_writing() {
    // E-03 종단 고정: 격리 APPDATA의 손상 설정·저널·잔재를 실제 바이너리로
    // 조회하고, 실행 전후 바이트 동일 + 격리 파일 없음을 확인한다.
    let (mut cmd, appdata) = cli_with_appdata();
    let dir = appdata.join("KakaoTalkQt6AdBlocker");
    std::fs::create_dir_all(dir.join("reflow-runtime")).unwrap();
    std::fs::write(dir.join("qt6_settings.json"), b"{not json").unwrap();
    std::fs::write(
        dir.join("restore_journal.json"),
        serde_json::json!({"schema_version": 1,
            "entries": [{"hwnd": 1, "pid": 2, "process_start": 3, "class_name": "C",
                         "was_visible": true, "hidden_at_ms": 4, "restored": false}],
            "respawn_hits_ms": []})
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("reflow-runtime").join("qt-reflow-state.json"),
        serde_json::json!({"session_id": "s-9", "status": "APPLIED_EXPERIMENT"}).to_string(),
    )
    .unwrap();
    let before: Vec<(std::path::PathBuf, Vec<u8>)> = {
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .map(|e| (e.path(), std::fs::read(e.path()).unwrap_or_default()))
            .collect();
        entries.sort();
        entries
    };
    let output = cmd.args(["--self-check", "--json"]).output().unwrap();
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    // 대상 유무와 무관한 단언을 먼저 둔다: 카카오톡 실행 중에도 바이트
    // 불변·격리 없음은 검증돼야 한다 (ISSUE-028).
    assert_eq!(report["runtime"]["settings"]["state"], "unreadable");
    assert_eq!(report["runtime"]["journal"]["state"], "ok");
    assert_eq!(report["runtime"]["journal"]["pending_entries"], 1);
    assert_eq!(report["runtime"]["reflow"]["residue"], true);
    assert_eq!(report["runtime"]["reflow"]["status"], "APPLIED_EXPERIMENT");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!text.contains("C:\\Users"), "report: {text}");
    let after: Vec<(std::path::PathBuf, Vec<u8>)> = {
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .map(|e| (e.path(), std::fs::read(e.path()).unwrap_or_default()))
            .collect();
        entries.sort();
        entries
    };
    assert_eq!(after, before, "self-check must not write");
    assert!(
        !dir.join("qt6_settings.corrupt-1.bak").exists()
            && std::fs::read_dir(&dir).unwrap().all(|e| {
                e.ok()
                    .is_some_and(|e| !e.file_name().to_string_lossy().contains("corrupt"))
            }),
        "self-check must not quarantine"
    );
    // 대상 분기는 호스트 실측을 그대로 둔다: 미실행이면 부재, 실행 중이면
    // 스키마(식별자·판정 필드·PII 부재)만 검증한다.
    if report["runtime"]["target"]["found"]
        .as_bool()
        .unwrap_or(false)
    {
        let target = &report["runtime"]["target"];
        assert!(
            target["target_pid"].as_u64().is_some_and(|pid| pid != 0),
            "target: {target}"
        );
        assert!(target["verified"].is_boolean(), "target: {target}");
        assert!(
            target["process_start_known"].is_boolean(),
            "target: {target}"
        );
        let exe = target["exe_file_name"].as_str().unwrap_or("");
        assert!(
            !exe.is_empty() && !exe.contains(['\\', '/']),
            "target: {target}"
        );
    } else {
        assert_eq!(report["runtime"]["target"]["found"], false);
    }
    let _ = std::fs::remove_dir_all(&appdata);
}

#[test]
fn startup_status_reports_registry_state() {
    // 읽기 전용 조회: 임시 APPDATA에서 실제 바이너리로 확인한다.
    let (mut cmd, appdata) = cli_with_appdata();
    let output = cmd.arg("--startup-status").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("startup: registered:")
            || stdout.contains("startup: not registered")
            || stdout.contains("startup: stale:")
            || stdout.contains("startup: disabled:"),
        "unexpected output: {stdout}"
    );
    assert!(!appdata.exists(), "status must not write app settings");
    let _ = std::fs::remove_dir_all(&appdata);
}

#[test]
fn bundled_profile_loads_outside_checkout() {
    let output = cli().args(["--self-check", "--json"]).output().unwrap();
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["profile"], "ok(kakaotalk-qt6-beta-26.9.2.447)");
}

#[test]
fn explicit_missing_profile_does_not_fall_back() {
    let output = cli()
        .args(["--inspect", "--profile"])
        .arg(std::env::temp_dir().join(format!("qt6-missing-profile-{}.json", std::process::id())))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&output.stderr).contains("profile read failed"));
}

#[test]
fn explicit_invalid_profile_does_not_fall_back() {
    // Cargo.toml exists but is not a JSON profile. No mutable shared fixture.
    let output = cli()
        .args(["--inspect", "--profile"])
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&output.stderr).contains("profile invalid"));
}

#[test]
fn failed_initialization_never_acknowledges_update_readiness() {
    let (mut cmd, appdata) = cli_with_appdata();
    std::fs::create_dir_all(&appdata).unwrap();
    let ready = appdata.join("ready");
    let output = cmd
        .args(["--watch", "--shadow", "--profile"])
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .env(qt6_updater::READY_FILE_ENV, &ready)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(4));
    assert!(
        !ready.exists(),
        "a failed session must not approve an update"
    );
    std::fs::remove_dir(appdata).unwrap();
}

#[test]
fn unsupported_action_is_rejected_by_the_real_cli_before_target_discovery() {
    let (mut cmd, appdata) = cli_with_appdata();
    std::fs::create_dir_all(&appdata).unwrap();
    let path = appdata.join("unsupported-profile.json");
    let mut profile: serde_json::Value =
        serde_json::from_str(include_str!("../../../profiles/beta-26.9.2.447.json")).unwrap();
    profile["rules"]["bottom_banner"]["action"] = "None".into();
    std::fs::write(&path, profile.to_string()).unwrap();
    let output = cmd
        .args(["--inspect", "--profile"])
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&output.stderr).contains("supported strategy/action"));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(appdata).unwrap();
}
