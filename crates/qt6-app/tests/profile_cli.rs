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
fn stop_request_is_acknowledged_without_touching_real_appdata() {
    // 임시 APPDATA에서만 동작하므로 실제 사용자 데이터를 건드리지 않는다.
    let (mut cmd, appdata) = cli_with_appdata();
    let output = cmd.arg("--stop").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("stop requested"), "{stdout}");
    let request = appdata
        .join("KakaoTalkQt6AdBlocker")
        .join("watch-stop.request");
    assert!(request.is_file());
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
