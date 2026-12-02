//! 백업·복구 (SRP: 교체 전후의 백업 수명만 담당).
//!
//! 고정 이름 백업(`app.exe.old`) + 해시 사이드카로 교체·롤백·중단 복구를
//! 예측 가능하게 한다. 기록이 없는 구버전 설치는 종전대로 진행한다.

use std::path::{Path, PathBuf};

use super::error::HelperError;
use super::hash::sha256_file;

/// 설치된 실행 파일 옆의 표준 백업 (`app.exe` → `app.exe.old`).
/// 고정 이름 하나로 복구를 예측 가능하게 한다.
pub fn backup_path_for(current: &Path) -> PathBuf {
    current.with_extension("exe.old")
}

/// 백업 무결성 기록 (`app.exe.old` → `app.exe.old.sha256`).
///
/// 교체 전 백업의 sha256을 별도 파일에 기록한다. 롤백·복구는
/// 백업 해시를 이 기록과 대조해 변조·부분 손상을 걸러낸다. 기록이 없는
/// 구버전 설치는 종전대로 진행한다 (거부하지 않음).
pub fn backup_hash_path_for(current: &Path) -> PathBuf {
    let mut sidecar = backup_path_for(current).into_os_string();
    sidecar.push(".sha256");
    PathBuf::from(sidecar)
}

/// 설치 직전까지 오류를 전파해 검증 가능한 백업을 확보한다.
pub(crate) fn record_backup_hash(current: &Path) -> std::io::Result<()> {
    let hash = sha256_file(&backup_path_for(current))?;
    let mut sidecar = std::fs::File::create(backup_hash_path_for(current))?;
    use std::io::Write as _;
    writeln!(sidecar, "{hash}")?;
    sidecar.sync_all()
}

/// An absent sidecar is accepted only for pre-transaction installations.
pub(crate) fn verify_backup_hash(current: &Path) -> Result<(), HelperError> {
    let sidecar = backup_hash_path_for(current);
    let expected = match std::fs::read_to_string(&sidecar) {
        Ok(text) => text.trim().to_string(),
        Err(err)
            if err.kind() == std::io::ErrorKind::NotFound && !has_pending_install(current)? =>
        {
            return Ok(());
        }
        Err(err) => {
            return Err(HelperError::RollbackFailed(format!(
                "cannot read backup checksum: {err}"
            )));
        }
    };
    let actual = sha256_file(&backup_path_for(current))
        .map_err(|err| HelperError::RollbackFailed(format!("cannot hash backup: {err}")))?;
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(HelperError::RollbackFailed(
            "backup checksum mismatch; backup preserved".into(),
        ));
    }
    Ok(())
}

fn pending_path(current: &Path) -> PathBuf {
    current.with_extension("exe.update-pending")
}

pub fn has_pending_install(current: &Path) -> Result<bool, HelperError> {
    pending_path(current).try_exists().map_err(|err| {
        HelperError::RollbackFailed(format!("cannot check update transaction: {err}"))
    })
}

pub(crate) fn mark_install_pending(current: &Path) -> std::io::Result<()> {
    use std::io::Write as _;
    let path = pending_path(current);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(b"pending\n")?;
    file.sync_all()
}

pub(crate) fn confirm_install(current: &Path) -> Result<(), HelperError> {
    match std::fs::remove_file(pending_path(current)) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(HelperError::RollbackFailed(format!(
            "cannot finish update transaction: {err}"
        ))),
    }
}

/// Roll back a pending replacement even when the new executable is present.
pub fn recover_interrupted_swap(current: &Path) -> Result<bool, HelperError> {
    let backup = backup_path_for(current);
    if has_pending_install(current)? {
        super::transaction::restore_previous_version(current)?;
    } else {
        if current.exists() || !backup.exists() {
            return Ok(false);
        }
        verify_backup_hash(current)?;
        if std::fs::metadata(&backup).map_or(true, |meta| !meta.is_file() || meta.len() == 0) {
            return Err(HelperError::RollbackFailed("usable backup missing".into()));
        }
        std::fs::rename(&backup, current).map_err(|err| {
            HelperError::RollbackFailed(format!("interrupted update recovery failed: {err}"))
        })?;
    }
    eprintln!("recover: restored interrupted update");
    Ok(true)
}
