//! 헬퍼 교체·복구 통합 테스트 (임시 디렉토리, Win32 불필요).

use std::path::PathBuf;
use std::time::Duration;

use qt6_updater::{
    HELPER_PROTOCOL, PreparedInstall, READY_FILE_ENV, UpdateOptions, backup_hash_path_for,
    backup_path_for, discard_replacement, recover_interrupted_swap, restore_previous_version,
    sanitize_command_env, should_relaunch_previous, should_strip_env_var, update_executable_with,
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
    assert_eq!(HELPER_PROTOCOL, "qt6-adblocker-updater-protocol-3");
}

#[cfg(windows)]
#[test]
fn independent_open_is_exclusive_and_the_child_holds_it_after_parent_drop() {
    let dir = tmp_case("업데이트 락");
    let current = dir.join("app.exe");
    let gate = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let run = || {
            let lock = qt6_updater::acquire_install_lock(&current);
            gate.wait();
            lock.is_ok()
        };
        let first = scope.spawn(run);
        let second = scope.spawn(run);
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });

    let lock = qt6_updater::acquire_install_lock(&current).unwrap();
    let released = dir.join("release");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "inherited_update_lock_child"])
        .env("QT6ADB_LOCK_FIXTURE", &current)
        .stdin(lock.try_clone().unwrap())
        .spawn()
        .unwrap();
    drop(lock);
    let rejected_during_handoff = qt6_updater::acquire_install_lock(&current).is_err();
    let unrelated_install = qt6_updater::acquire_install_lock(&dir.join("other.exe"));
    std::fs::write(released, []).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(rejected_during_handoff);
    assert!(unrelated_install.is_ok());
    drop(unrelated_install);
    assert!(qt6_updater::acquire_install_lock(&current).is_ok());
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn inherited_update_lock_child() {
    let Some(current) = std::env::var_os("QT6ADB_LOCK_FIXTURE").map(PathBuf::from) else {
        return;
    };
    qt6_updater::verify_inherited_install_lock(&current).unwrap();
    assert!(
        qt6_updater::verify_inherited_install_lock(&current.with_extension("wrong.exe")).is_err()
    );
    let released = current.with_file_name("release");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !released.exists() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(windows)]
#[test]
fn updater_cli_installs_with_handoff_and_recovers_when_the_default_path_is_missing() {
    use sha2::{Digest, Sha256};
    use std::process::{Command, Stdio};
    let dir = tmp_case("업데이터 교체");
    let current = dir.join("app.exe");
    let next = dir.join("download.exe");
    let backup = backup_path_for(&current);
    std::fs::write(&current, b"previous").unwrap();
    std::fs::write(&next, b"next").unwrap();

    let helper = || Command::new(env!("CARGO_BIN_EXE_qt6-updater"));
    let run = |mut child: std::process::Child| {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("update helper timed out");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(child.wait().unwrap().success());
    };

    let guard = qt6_updater::acquire_install_lock(&current).unwrap();
    let update = helper()
        .args(["--no-relaunch", "--inherited-update-lock", "--current"])
        .arg(&current)
        .arg("--replacement")
        .arg(&next)
        .arg("--sha256")
        .arg(hex::encode(Sha256::digest(b"next")))
        .stdin(guard)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    run(update);
    assert_eq!(std::fs::read(&current).unwrap(), b"next");
    assert!(!next.exists());
    assert!(!backup.exists());

    // Simulate the on-disk state if the updater is stopped between the two
    // fallback moves. The standalone helper works without the main EXE.
    std::fs::rename(&current, &backup).unwrap();
    let recover = helper()
        .args(["--recover", "--no-relaunch", "--current"])
        .arg(&current)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    run(recover);
    assert_eq!(std::fs::read(&current).unwrap(), b"next");

    // Interrupted readiness leaves a default executable plus a pending marker.
    std::fs::write(&current, b"not ready").unwrap();
    std::fs::write(
        qt6_updater::backup_hash_path_for(&current),
        hex::encode(Sha256::digest(b"next")),
    )
    .unwrap();
    let pending = current.with_extension("exe.update-pending");
    std::fs::write(&pending, b"pending\n").unwrap();
    let recover = helper()
        .args([
            "--recover",
            "--no-relaunch",
            "--inherited-update-lock",
            "--current",
        ])
        .arg(&current)
        .stdin(qt6_updater::acquire_install_lock(&current).unwrap())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    run(recover);
    assert_eq!(std::fs::read(&current).unwrap(), b"next");
    assert!(!pending.exists());
    std::fs::remove_dir_all(dir).unwrap();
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
fn commit_records_backup_hash_sidecar() {
    // 교체 성공 직후 백업 해시 사이드카가 기록된다.
    let dir = tmp_case("sidecar");
    let current = dir.join("kakaotalk-qt6-adblocker.exe");
    let replacement = dir.join("new.exe");
    std::fs::write(&current, b"OLD-version").unwrap();
    std::fs::write(&replacement, b"NEW-version").unwrap();
    let backup = backup_path_for(&current);
    PreparedInstall::prepare(&current, &replacement, None)
        .unwrap()
        .commit()
        .unwrap();
    let sidecar = std::fs::read_to_string(backup_hash_path_for(&current)).unwrap();
    assert_eq!(sidecar.trim().len(), 64, "sidecar must hold a sha256 hex");
    assert!(sidecar.trim().chars().all(|c| c.is_ascii_hexdigit()));
    assert!(backup.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rollback_rejects_tampered_backup() {
    // 백업이 사이드카 기록과 다르면 설치 전에 거부하고 설치본을 건드리지 않는다.
    let dir = tmp_case("tamper");
    let current = dir.join("kakaotalk-qt6-adblocker.exe");
    let replacement = dir.join("new.exe");
    std::fs::write(&current, b"V1").unwrap();
    std::fs::write(&replacement, b"V2").unwrap();
    PreparedInstall::prepare(&current, &replacement, None)
        .unwrap()
        .commit()
        .unwrap();
    assert_eq!(std::fs::read(&current).unwrap(), b"V2");
    let backup = backup_path_for(&current);
    std::fs::write(&backup, b"TAMPERED").unwrap();
    let err = restore_previous_version(&current).unwrap_err();
    assert!(
        matches!(err, qt6_updater::HelperError::RollbackFailed(_)),
        "unexpected: {err}"
    );
    assert_eq!(std::fs::read(&current).unwrap(), b"V2");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rollback_accepts_matching_backup() {
    // 기록과 일치하는 백업은 종전대로 복원된다.
    let dir = tmp_case("rb-ok");
    let current = dir.join("kakaotalk-qt6-adblocker.exe");
    let replacement = dir.join("new.exe");
    std::fs::write(&current, b"V1").unwrap();
    std::fs::write(&replacement, b"V2").unwrap();
    PreparedInstall::prepare(&current, &replacement, None)
        .unwrap()
        .commit()
        .unwrap();
    restore_previous_version(&current).unwrap();
    assert_eq!(std::fs::read(&current).unwrap(), b"V1");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interrupted_recovery_rejects_a_mismatched_backup_without_consuming_it() {
    // A damaged backup must remain available for diagnosis.
    let dir = tmp_case("recover-tamper");
    let current = dir.join("app.exe");
    let backup = backup_path_for(&current);
    std::fs::write(&backup, b"BAD").unwrap();
    std::fs::write(backup_hash_path_for(&current), "0".repeat(64)).unwrap();
    assert!(recover_interrupted_swap(&current).is_err());
    assert!(!current.exists());
    assert_eq!(std::fs::read(backup_path_for(&current)).unwrap(), b"BAD");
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

#[test]
fn preparation_is_non_destructive_and_commit_keeps_complete_backup() {
    let dir = tmp_case("prepare-commit");
    let current = dir.join("app.exe");
    let replacement = dir.join("download.exe");
    std::fs::write(&current, b"OLD").unwrap();
    std::fs::write(&replacement, b"NEW").unwrap();
    std::fs::write(backup_path_for(&current), b"PREVIOUS-BACKUP").unwrap();
    let prepared = PreparedInstall::prepare(&current, &replacement, None).unwrap();
    assert_eq!(std::fs::read(&current).unwrap(), b"OLD");
    assert_eq!(
        std::fs::read(backup_path_for(&current)).unwrap(),
        b"PREVIOUS-BACKUP"
    );
    drop(prepared);
    assert_eq!(std::fs::read(&current).unwrap(), b"OLD");
    PreparedInstall::prepare(&current, &replacement, None)
        .unwrap()
        .commit()
        .unwrap();
    assert_eq!(std::fs::read(&current).unwrap(), b"NEW");
    assert_eq!(std::fs::read(backup_path_for(&current)).unwrap(), b"OLD");
    restore_previous_version(&current).unwrap();
    assert_eq!(std::fs::read(&current).unwrap(), b"OLD");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn invalid_prepare_never_touches_installed_or_backup() {
    let dir = tmp_case("invalid-prepare");
    let current = dir.join("app.exe");
    let next = dir.join("next.exe");
    std::fs::write(&current, b"OLD").unwrap();
    std::fs::write(&next, b"NEW").unwrap();
    std::fs::write(backup_path_for(&current), b"BACKUP").unwrap();
    assert!(PreparedInstall::prepare(&current, &next, Some(&"0".repeat(64))).is_err());
    assert_eq!(std::fs::read(&current).unwrap(), b"OLD");
    assert_eq!(std::fs::read(backup_path_for(&current)).unwrap(), b"BACKUP");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn installed_file_cannot_be_used_as_failed_download() {
    let dir = tmp_case("alias");
    let current = dir.join("app.exe");
    std::fs::write(&current, b"INSTALLED").unwrap();
    let result = update_executable_with(
        &current,
        &current,
        0,
        std::time::Duration::ZERO,
        &UpdateOptions {
            expected_sha256: Some("0".repeat(64)),
            ..Default::default()
        },
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(&current).unwrap(), b"INSTALLED");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interrupted_swap_recovers_backup_then_installs() {
    let dir = tmp_case("crash-recover");
    let current = dir.join("app.exe");
    let replacement = dir.join("next.exe");
    let backup = backup_path_for(&current);
    std::fs::write(&backup, b"OLD-VERSION").unwrap();
    assert!(!current.exists());
    std::fs::write(&replacement, b"NEW-VERSION").unwrap();

    let res = update_executable_with(
        &current,
        &replacement,
        0,
        Duration::from_secs(5),
        &UpdateOptions {
            relaunch: false,
            ..Default::default()
        },
    );
    assert!(res.is_ok(), "{:?}", res.err());
    assert_eq!(std::fs::read(&current).unwrap(), b"NEW-VERSION");
    assert!(!backup.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interrupted_swap_with_missing_replacement_restores_current() {
    let dir = tmp_case("crash-norepl");
    let current = dir.join("app.exe");
    let backup = backup_path_for(&current);
    std::fs::write(&backup, b"OLD-VERSION").unwrap();

    let res = update_executable_with(
        &current,
        &dir.join("gone.exe"),
        0,
        Duration::from_secs(5),
        &UpdateOptions::default(),
    );
    assert!(matches!(
        res,
        Err(qt6_updater::HelperError::ReplacementMissing(_))
    ));
    assert_eq!(std::fs::read(&current).unwrap(), b"OLD-VERSION");
    assert!(!backup.exists(), "recovery consumes the backup");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn first_move_failure_leaves_current_intact() {
    let dir = tmp_case("firstmove");
    let current = dir.join("app.exe");
    let replacement = dir.join("next.exe");
    std::fs::write(&current, b"OLD").unwrap();
    std::fs::write(&replacement, b"NEW").unwrap();
    let backup = backup_path_for(&current);
    std::fs::create_dir_all(&backup).unwrap();

    let res = update_executable_with(
        &current,
        &replacement,
        0,
        Duration::from_secs(5),
        &UpdateOptions {
            relaunch: false,
            ..Default::default()
        },
    );
    assert!(
        matches!(res, Err(qt6_updater::HelperError::BackupFailed(_))),
        "expected BackupFailed, got {res:?}"
    );
    assert_eq!(std::fs::read(&current).unwrap(), b"OLD");
    assert!(
        replacement.exists(),
        "replacement must not be consumed on first-move failure"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_backup_is_not_lock_related() {
    let dir = tmp_case("missing-class");
    let current = dir.join("app.exe");
    std::fs::write(&current, b"X").unwrap();
    let err = restore_previous_version(&current).unwrap_err();
    assert!(err.is_missing_backup());
    assert!(!err.is_lock_related());
    assert!(matches!(err, qt6_updater::HelperError::RollbackFailed(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lock_related_classification() {
    use qt6_updater::HelperError;
    assert!(HelperError::WaitTimeout(1).is_lock_related());
    assert!(HelperError::BackupFailed("x".into()).is_lock_related());
    assert!(HelperError::ReplaceFailed("x".into()).is_lock_related());
    assert!(!HelperError::ReplacementHashMismatch("x".into()).is_lock_related());
    assert!(!HelperError::ReplacementEmpty("x".into()).is_lock_related());
    assert!(should_relaunch_previous(&HelperError::BackupFailed(
        "x".into()
    )));
    assert!(!should_relaunch_previous(&HelperError::WaitTimeout(1)));
}

#[test]
#[cfg(windows)]
fn running_exe_is_replaced_via_rename_away() {
    let dir = tmp_case("running");
    let current = dir.join("app.exe");
    let replacement = dir.join("next.exe");
    let system_ping = std::path::Path::new(r"C:\Windows\System32\PING.EXE");
    assert!(system_ping.is_file(), "PING.EXE must exist for this test");
    std::fs::copy(system_ping, &current).unwrap();
    std::fs::write(&replacement, b"NEW-VERSION").unwrap();

    let mut child = std::process::Command::new(&current)
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn running copy");
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(
        child.try_wait().unwrap().is_none(),
        "child must still be running during swap"
    );

    let res = update_executable_with(
        &current,
        &replacement,
        0,
        Duration::from_secs(5),
        &UpdateOptions {
            relaunch: false,
            ..Default::default()
        },
    );
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        res.is_ok(),
        "rename-rename must replace a running exe: {res:?}"
    );
    assert_eq!(std::fs::read(&current).unwrap(), b"NEW-VERSION");
    // The old image (now at the backup path) may still be mapped by the just
    // killed child, so backup cleanup is best-effort. A leftover stale backup
    // is overwritten by the next run, never fatal.
    let backup = backup_path_for(&current);
    if backup.exists() {
        assert!(!std::fs::read(&backup).unwrap().is_empty());
    }
    let _ = std::fs::remove_file(&backup);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sanitize_probe_child_sees_no_bootloader_markers() {
    let me = std::env::current_exe().unwrap();
    let mut cmd = std::process::Command::new(me);
    cmd.arg("--exact")
        .arg("sanitize_probe_child_qt6")
        .arg("--nocapture")
        .env("QT6ADB_SANITIZE_PROBE_ACTIVE", "1")
        .env("_MEIPASS", "leaked-parent-temp")
        .env("_PYI_ARCHIVE_FILE", "leaked-archive")
        .env(READY_FILE_ENV, "leaked-handshake");
    sanitize_command_env(&mut cmd);
    cmd.env("QT6ADB_SANITIZE_PROBE_ACTIVE", "1");
    let status = cmd.status().expect("spawn probe child");
    assert!(status.success(), "sanitized child leaked protected env");
}

#[test]
fn sanitize_probe_child_qt6() {
    if std::env::var_os("QT6ADB_SANITIZE_PROBE_ACTIVE").is_none() {
        return;
    }
    let mut leaked = Vec::new();
    for key in ["_MEIPASS", "_PYI_ARCHIVE_FILE", READY_FILE_ENV] {
        if std::env::var_os(key).is_some() {
            leaked.push(key);
        }
    }
    if leaked.is_empty() {
        std::process::exit(0);
    } else {
        eprintln!("leaked env into sanitized child: {leaked:?}");
        std::process::exit(1);
    }
}
