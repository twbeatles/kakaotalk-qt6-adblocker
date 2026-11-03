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
fn stop_without_running_watcher_reports_and_leaves_no_request() {
    // 임시 APPDATA에서만 동작하므로 실제 사용자 데이터를 건드리지 않는다.
    // 단일 인스턴스 뮤텍스는 세션 단위라 APPDATA로 격리되지 않으므로,
    // 상주 감시기가 실행 중이면 이 테스트는 건너뛴다 (환경 전제).
    #[cfg(windows)]
    if qt6_win32::InstanceMutex::acquire().is_err() {
        eprintln!("skip: watcher running in this session");
        return;
    }
    let (mut cmd, appdata) = cli_with_appdata();
    let output = cmd.arg("--stop").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("실행 중인 상주 감시기가 없습니다"),
        "stop the tray watcher before running tests: {stdout}"
    );
    // 받을 인스턴스가 없는 요청은 남기지 않는다 (다음 실행을 끝내지 않게).
    let request = appdata
        .join("KakaoTalkQt6AdBlocker")
        .join("watch-stop.request");
    assert!(!request.exists());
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
