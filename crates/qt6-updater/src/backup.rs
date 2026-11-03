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
/// 교체 성공 직후 백업의 sha256을 별도 파일에 기록한다. 롤백·복구는
/// 백업 해시를 이 기록과 대조해 변조·부분 손상을 걸러낸다. 기록이 없는
/// 구버전 설치는 종전대로 진행한다 (거부하지 않음).
pub fn backup_hash_path_for(current: &Path) -> PathBuf {
    let mut sidecar = backup_path_for(current).into_os_string();
    sidecar.push(".sha256");
    PathBuf::from(sidecar)
}

/// 교체 성공 직후 백업 해시를 기록한다. 실패해도 교체 자체는 유지하고
/// 경고만 남긴다 (기록은 차회 검증의 정확도를 높이는 부가물이다).
pub(crate) fn record_backup_hash(current: &Path) {
    let backup = backup_path_for(current);
    match sha256_file(&backup) {
        Ok(hash) => {
            if let Err(err) = std::fs::write(backup_hash_path_for(current), format!("{hash}\n")) {
                eprintln!("update: backup hash record failed: {err}");
            }
        }
        Err(err) => eprintln!("update: backup hash record failed: {err}"),
    }
}

/// 백업 해시를 사이드카 기록과 대조한다. 기록이 없으면(구버전 설치)
/// 종전대로 진행한다. `enforce`가 거짓이면(중단 복구 경로) 불일치해도
/// 설치본이 없는 상태를 남기지 않기 위해 경고만 하고 진행한다.
pub(crate) fn verify_backup_hash(current: &Path, enforce: bool) -> Result<(), HelperError> {
    let sidecar = backup_hash_path_for(current);
    let expected = match std::fs::read_to_string(&sidecar) {
        Ok(text) => text.trim().to_string(),
        Err(_) => return Ok(()),
    };
    let backup = backup_path_for(current);
    let actual = sha256_file(&backup).map_err(|err| {
        HelperError::RollbackFailed(format!(
            "backup hash check failed ({}): {err}",
            backup.display()
        ))
    })?;
    if actual.eq_ignore_ascii_case(&expected) {
        return Ok(());
    }
    let message = format!(
        "backup hash mismatch ({} may be tampered): expected {expected}, got {actual}",
        backup.display()
    );
    if enforce {
        Err(HelperError::RollbackFailed(message))
    } else {
        eprintln!("recover: {message} — proceeding to avoid a missing install");
        Ok(())
    }
}

/// 이전 실행이 두 rename 사이에서 중단된 상태 복구: `current`가 없고
/// 백업이 있으면 백업을 되돌린다. 다음 시도가 설치 상태에서 시작한다.
pub fn recover_interrupted_swap(current: &Path) -> Result<bool, HelperError> {
    let backup = backup_path_for(current);
    if current.exists() || !backup.exists() {
        return Ok(false);
    }
    // 중단 상태에서도 백업 변조는 경고한다. current가 없어 복구 자체를
    // 막을 수는 없으므로(벽돌 방지) 경고 후 진행한다.
    verify_backup_hash(current, false)?;
    std::fs::rename(&backup, current).map_err(|err| {
        HelperError::RollbackFailed(format!(
            "interrupted update recovery failed ({} -> {}): {err}",
            backup.display(),
            current.display()
        ))
    })?;
    eprintln!("recover: restored interrupted update {}", current.display());
    Ok(true)
}
