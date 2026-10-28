use std::process::Command;

fn cli() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kakaotalk-qt6-adblocker"));
    // Temp is outside the checkout, as with shortcuts and login startup.
    cmd.current_dir(std::env::temp_dir());
    cmd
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
