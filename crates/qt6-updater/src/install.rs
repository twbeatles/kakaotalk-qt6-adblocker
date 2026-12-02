//! 교체 실행 (SRP: 검증된 스테이징을 원자 교체로 커밋만 담당).
//!
//! 대기·백업·준비·재실행의 상세는 `super::process`·`super::backup`·
//! `super::transaction`·`super::readiness`가 소유한다 (DIP).

use std::path::Path;
use std::time::Duration;

use super::backup::{backup_path_for, recover_interrupted_swap};
use super::error::HelperError;
use super::hash::sha256_file;
use super::options::UpdateOptions;
use super::process::wait_for_process_exit;
use super::readiness::launch_verified;
use super::transaction::{PreparedInstall, restore_previous_version};

/// 설치하지 않기로 한 스테이징 파일을 버린다.
pub fn discard_replacement(replacement: &Path) {
    if replacement.is_file() {
        let _ = std::fs::remove_file(replacement);
    }
}

pub fn update_executable(
    current: &Path,
    replacement: &Path,
    pid: u32,
    timeout: Duration,
    relaunch: bool,
) -> Result<(), HelperError> {
    update_executable_with(
        current,
        replacement,
        pid,
        timeout,
        &UpdateOptions {
            relaunch,
            ..UpdateOptions::default()
        },
    )
}

pub fn update_executable_with(
    current: &Path,
    replacement: &Path,
    pid: u32,
    timeout: Duration,
    options: &UpdateOptions,
) -> Result<(), HelperError> {
    let relaunch = options.relaunch;
    eprintln!(
        "update: {} -> {} (pid {pid})",
        replacement.display(),
        current.display()
    );

    // 1. 대상 프로세스 종료 대기.
    wait_for_process_exit(pid, timeout)?;

    // 1b. rename 사이 중단 복구.
    recover_interrupted_swap(current)?;

    // 2. 경로 검증.
    if !current.exists() {
        return Err(HelperError::CurrentMissing(current.to_path_buf()));
    }
    if !replacement.exists() {
        return Err(HelperError::ReplacementMissing(replacement.to_path_buf()));
    }
    let source = replacement.canonicalize().ok();
    if source.is_some()
        && (source == current.canonicalize().ok()
            || source == backup_path_for(current).canonicalize().ok())
    {
        return Err(HelperError::ReplaceFailed(
            "replacement must be a separate download".into(),
        ));
    }
    let meta = std::fs::metadata(replacement)
        .map_err(|_e| HelperError::ReplacementMissing(replacement.to_path_buf()))?;
    if meta.len() == 0 {
        return Err(HelperError::ReplacementEmpty(replacement.to_path_buf()));
    }
    if let Some(expected) = options.expected_sha256.as_deref() {
        let actual = sha256_file(replacement)
            .map_err(|err| HelperError::ReplacementHashMismatch(err.to_string()))?;
        if !actual.eq_ignore_ascii_case(expected) {
            eprintln!("update: staged file hash mismatch (expected {expected}, got {actual})");
            let _ = std::fs::remove_file(replacement);
            return Err(HelperError::ReplacementHashMismatch(format!(
                "expected {expected}, got {actual}"
            )));
        }
        eprintln!("update: staged file re-verified before replacement");
    }

    // 준비·동기화 후 교체: 준비 실패는 설치본을 건드리지 않는다.
    PreparedInstall::prepare(current, replacement, options.expected_sha256.as_deref())?
        .commit_pending()?;
    let backup = backup_path_for(current);
    let _ = std::fs::remove_file(replacement);

    // 6. 요청 시 새 버전 실행.
    if relaunch {
        let mut cmd = std::process::Command::new(current);
        cmd.args(&options.relaunch_args)
            .stdin(std::process::Stdio::null());
        if let Err(err) = launch_verified(&mut cmd, options.readiness_timeout) {
            eprintln!("update: new app did not become ready, rolling back: {err}");
            restore_previous_version(current)?;
            return Err(HelperError::RelaunchFailed(err));
        }
    }

    super::backup::confirm_install(current)?;
    // 7. 백업 정리.
    let _ = std::fs::remove_file(&backup);
    let _ = std::fs::remove_file(super::backup::backup_hash_path_for(current));
    eprintln!("update: self-update completed successfully");
    Ok(())
}
