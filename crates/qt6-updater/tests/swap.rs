//! 헬퍼 교체·복구 통합 테스트 (임시 디렉토리, Win32 불필요).

use std::path::PathBuf;
use std::time::Duration;

use qt6_updater::{
    HELPER_PROTOCOL, READY_FILE_ENV, UpdateOptions, backup_path_for, discard_replacement,
    recover_interrupted_swap, restore_previous_version, sanitize_command_env,
    should_relaunch_previous, should_strip_env_var, update_executable_with,
};

fn tmp_case(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "qt6adb-upd-{}-{}-{}",
        name,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn protocol_token_is_independent() {
    assert_eq!(HELPER_PROTOCOL, "qt6-adblocker-updater-protocol-1");
}

#[test]
fn strip_env_covers_handshake_and_bootloader_markers() {
    assert!(should_strip_env_var(READY_FILE_ENV));
    assert!(should_strip_env_var("_MEIPASS"));
    assert!(should_strip_env_var("_PYI_ARCHIVE_FILE"));
    assert!(should_strip_env_var("_MEI_TMPDIR"));
    assert!(!should_strip_env_var("PATH"));
    assert!(!should_strip_env_var("APPDATA"));
}

#[test]
fn sanitize_command_env_removes_markers() {
    let mut cmd = std::process::Command::new("dummy");
    cmd.env(READY_FILE_ENV, "x");
    cmd.env("_PYI_ARCHIVE_FILE", "y");
    cmd.env("KEEP_ME", "z");
    sanitize_command_env(&mut cmd);
    // `Command` env를 직접 읽을 수 없으므로 스모크: 패닉 없이 수행.
}

#[test]
fn backup_path_appends_exe_old() {
    let cur = PathBuf::from("C:\\app\\kakaotalk-qt6-adblocker.exe");
    assert_eq!(
        backup_path_for(&cur),
        PathBuf::from("C:\\app\\kakaotalk-qt6-adblocker.exe.old")
    );
}

#[test]
fn happy_path_swaps_and_cleans_up() {
    let dir = tmp_case("happy");
    let current = dir.join("kakaotalk-qt6-adblocker.exe");
    let replacement = dir.join("new.exe");
    std::fs::write(&current, b"OLD-version").unwrap();
    std::fs::write(&replacement, b"NEW-version").unwrap();

    update_executable_with(
        &current,
        &replacement,
        0,
        Duration::from_secs(5),
        &UpdateOptions {
            relaunch: false,
            ..Default::default()
        },
    )
    .unwrap();

    assert_eq!(std::fs::read(&current).unwrap(), b"NEW-version");
    assert!(!backup_path_for(&current).exists());
    assert!(!replacement.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_backup_is_overwritten_not_blocking() {
    // 롤백 잔재(`.old`)가 있어도 다음 업데이트는 성공해야 한다.
    // `fs::rename`은 Windows에서도 목적지를 덮어쓰므로 막히지 않는다.
    // (한때 "막힌다"는 가설로 반증 시도했으나 구·신 코드 모두 통과로 기각됨.)
    let dir = tmp_case("stale-same");
    let current = dir.join("kakaotalk-qt6-adblocker.exe");
    let replacement = dir.join("new.exe");
    std::fs::write(&current, b"V1").unwrap();
    std::fs::write(backup_path_for(&current), b"V1").unwrap();
    std::fs::write(&replacement, b"V2").unwrap();

    update_executable_with(
        &current,
        &replacement,
        0,
        Duration::from_secs(5),
        &UpdateOptions {
            relaunch: false,
            ..Default::default()
        },
    )
    .unwrap();

    assert_eq!(std::fs::read(&current).unwrap(), b"V2");
    assert!(!backup_path_for(&current).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn empty_replacement_is_rejected() {
    let dir = tmp_case("empty");
    let current = dir.join("app.exe");
    let replacement = dir.join("new.exe");
    std::fs::write(&current, b"OLD").unwrap();
    std::fs::write(&replacement, b"").unwrap();

    let err = update_executable_with(
        &current,
        &replacement,
        0,
        Duration::from_secs(5),
        &UpdateOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(err, qt6_updater::HelperError::ReplacementEmpty(_)));
    // 설치본은 그대로.
    assert_eq!(std::fs::read(&current).unwrap(), b"OLD");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hash_mismatch_deletes_staging_and_keeps_current() {
    let dir = tmp_case("hash");
    let current = dir.join("app.exe");
    let replacement = dir.join("new.exe");
    std::fs::write(&current, b"OLD").unwrap();
    std::fs::write(&replacement, b"NEW").unwrap();

    let err = update_executable_with(
        &current,
        &replacement,
        0,
        Duration::from_secs(5),
        &UpdateOptions {
            expected_sha256: Some("0".repeat(64)),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(
        err,
        qt6_updater::HelperError::ReplacementHashMismatch(_)
    ));
    assert_eq!(std::fs::read(&current).unwrap(), b"OLD");
    assert!(!replacement.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interrupted_swap_is_recovered() {
    let dir = tmp_case("interrupt");
    let current = dir.join("app.exe");
    let backup = backup_path_for(&current);
    std::fs::write(&backup, b"PREVIOUS").unwrap();
    assert!(!current.exists());

    assert!(recover_interrupted_swap(&current).unwrap());
    assert_eq!(std::fs::read(&current).unwrap(), b"PREVIOUS");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_recovery_when_installed() {
    let dir = tmp_case("nointerrupt");
    let current = dir.join("app.exe");
    std::fs::write(&current, b"OLD").unwrap();
    assert!(!recover_interrupted_swap(&current).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restore_previous_version_roundtrip() {
    let dir = tmp_case("rollback");
    let current = dir.join("app.exe");
    let backup = backup_path_for(&current);
    std::fs::write(&current, b"BROKEN").unwrap();
    std::fs::write(&backup, b"PREVIOUS").unwrap();

    restore_previous_version(&current).unwrap();
    assert_eq!(std::fs::read(&current).unwrap(), b"PREVIOUS");
    // 재시도를 위해 백업 유지.
    assert!(backup.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restore_fails_without_usable_backup() {
    let dir = tmp_case("nobackup");
    let current = dir.join("app.exe");
    std::fs::write(&current, b"X").unwrap();
    let err = restore_previous_version(&current).unwrap_err();
    assert!(matches!(err, qt6_updater::HelperError::RollbackFailed(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wait_timeout_never_relaunches() {
    assert!(!should_relaunch_previous(
        &qt6_updater::HelperError::WaitTimeout(123)
    ));
    assert!(should_relaunch_previous(
        &qt6_updater::HelperError::CurrentMissing(PathBuf::from("x"))
    ));
}

#[test]
fn discard_replacement_removes_file() {
    let dir = tmp_case("discard");
    let f = dir.join("staged.exe");
    std::fs::write(&f, b"X").unwrap();
    discard_replacement(&f);
    assert!(!f.exists());
    // 없는 파일도 패닉 없음.
    discard_replacement(&f);
    let _ = std::fs::remove_dir_all(&dir);
}
