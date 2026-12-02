//! 설치 경로를 유지하는 교체 트랜잭션.
//!
//! 원본: `kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-updater/src/transaction.rs`, 커밋 `87e697f`, MIT)
//! 기존 EXE의 검증 가능한 백업을 준비한 뒤 한 번의 rename을 시도한다.
//! 실행 중인 이미지의 공유 제한으로 덮어쓸 수 없으면 이름 변경으로
//! 우회하고, 두 번째 이동 실패 시 이전 EXE를 즉시 되돌린다.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{HelperError, backup_path_for, sha256_file};

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn os_code(err: &io::Error) -> Option<i32> {
    err.raw_os_error()
}

fn is_lock_error(err: &io::Error) -> bool {
    matches!(os_code(err), Some(5 | 32 | 33))
}

fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match fs::rename(source, destination) {
            Err(err)
                if cfg!(windows) && is_lock_error(&err) && std::time::Instant::now() < deadline =>
            {
                // 종료 직후 자식이나 백신 스캔이 이미지 매핑을 잠시 잡을 수 있다.
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

struct PendingFile(PathBuf);
impl Drop for PendingFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn synced_copy(source: &Path, destination: &Path) -> io::Result<PendingFile> {
    let mut input = File::open(source)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temporary = destination.with_file_name(format!(
        ".qt6adb-install-{}-{stamp}-{}.tmp",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let pending = PendingFile(temporary);
    io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    Ok(pending)
}

fn trash_path_beside(current: &Path) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    current.with_file_name(format!(
        ".qt6adb-install-trash-{}-{stamp}-{}.tmp",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ))
}

fn describe_paths(current: &Path, backup: &Path) -> String {
    let cur_meta = fs::metadata(current);
    let bak_meta = fs::metadata(backup);
    format!(
        "current={} (exists={}, len={:?}) backup={} (exists={}, len={:?})",
        current.display(),
        current.exists(),
        cur_meta.map(|m| m.len()).ok(),
        backup.display(),
        backup.exists(),
        bak_meta.map(|m| m.len()).ok(),
    )
}

/// 준비된 파일은 다운로드 위치와 무관하게 `current` 옆에 둔다.
/// commit 전 drop은 설치본을 건드리지 않는다.
pub struct PreparedInstall {
    current: PathBuf,
    replacement: PendingFile,
}

impl PreparedInstall {
    pub fn prepare(
        current: &Path,
        replacement: &Path,
        expected: Option<&str>,
    ) -> Result<Self, HelperError> {
        if current == replacement || current.canonicalize().ok() == replacement.canonicalize().ok()
        {
            return Err(HelperError::ReplaceFailed(
                "replacement equals current".into(),
            ));
        }
        if fs::metadata(replacement).map_or(true, |m| m.len() == 0) {
            return Err(HelperError::ReplacementEmpty(replacement.to_path_buf()));
        }
        let local = synced_copy(replacement, current)
            .map_err(|e| HelperError::ReplaceFailed(e.to_string()))?;
        if let Some(expected) = expected {
            let actual = sha256_file(&local.0)
                .map_err(|e| HelperError::ReplacementHashMismatch(e.to_string()))?;
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(HelperError::ReplacementHashMismatch(actual));
            }
        }
        Ok(Self {
            current: current.to_path_buf(),
            replacement: local,
        })
    }

    pub fn commit(self) -> Result<(), HelperError> {
        let current = self.current.clone();
        self.commit_pending()?;
        super::backup::confirm_install(&current)
    }

    pub(crate) fn commit_pending(self) -> Result<(), HelperError> {
        self.commit_with(replace_file)
    }

    fn commit_with(
        self,
        mut install: impl FnMut(&Path, &Path) -> io::Result<()>,
    ) -> Result<(), HelperError> {
        if super::backup::has_pending_install(&self.current)? {
            return Err(HelperError::ReplaceFailed(
                "an earlier update must be recovered first".into(),
            ));
        }
        let backup = backup_path_for(&self.current);
        let backup_error = |err: io::Error| {
            HelperError::BackupFailed(format!(
                "backup preparation failed: {err} (os={:?}) | {}",
                os_code(&err),
                describe_paths(&self.current, &backup)
            ))
        };
        if backup.is_dir() {
            return Err(backup_error(io::Error::other("backup path is a directory")));
        }
        let copy = synced_copy(&self.current, &backup).map_err(backup_error)?;
        replace_file(&copy.0, &backup).map_err(backup_error)?;
        crate::record_backup_hash(&self.current).map_err(backup_error)?;
        super::backup::mark_install_pending(&self.current).map_err(backup_error)?;
        let result = install(&self.replacement.0, &self.current).or_else(|err| {
            if cfg!(windows) && is_lock_error(&err) {
                return replace_via_rename_away(&self.current, &self.replacement.0, install);
            }
            Err(err)
        });
        result.map_err(|err| {
            let repair_error = match (sha256_file(&self.current), sha256_file(&backup)) {
                (Ok(current), Ok(previous)) if current == previous => {
                    super::backup::confirm_install(&self.current).err()
                }
                _ => restore_previous_version(&self.current).err(),
            };
            HelperError::ReplaceFailed(format!(
                "install replacement failed: {err} (os={:?}) | {}{}",
                os_code(&err),
                describe_paths(&self.current, &backup),
                repair_error.map_or(String::new(), |error| format!(
                    " | recover with qt6-updater --recover: {error}"
                )),
            ))
        })
    }
}

fn replace_via_rename_away(
    current: &Path,
    replacement: &Path,
    install: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let previous = trash_path_beside(current);
    replace_file(current, &previous)?;
    if let Err(error) = install(replacement, current) {
        if let Err(rollback) = replace_file(&previous, current) {
            return Err(io::Error::other(format!(
                "{error}; rename back failed: {rollback}"
            )));
        }
        return Err(error);
    }
    let _ = fs::remove_file(previous);
    Ok(())
}

/// 구형 헬퍼가 남긴 깨진 설치본까지 복구한다. 호출 전에 앱을 먼저 멈춰야 한다.
///
/// - 백업이 없거나 비어 있으면 `usable backup missing`으로 실패한다. 이는
///   업데이트 성공 후 백업이 정리된 정상 상태에서도 나올 수 있으므로,
///   호출자는 "차단기 종료"가 아니라 "복구할 것 없음"으로 안내해야 한다.
/// - 설치본이 잠겨 있어 덮어쓰기가 안 되면(WinError 5/32/33) 이름 변경으로
///   우회한다: 설치본을 trash 이름으로 옮기고 백업 복사본을 그 자리로
///   옮긴다. 백업 원본은 재시도를 위해 남긴다.
pub fn restore_previous_version(current: &Path) -> Result<(), HelperError> {
    restore_previous_image(current)?;
    super::backup::confirm_install(current)
}

fn restore_previous_image(current: &Path) -> Result<(), HelperError> {
    let backup = backup_path_for(current);
    if !backup.is_file() || fs::metadata(&backup).map_or(true, |m| m.len() == 0) {
        return Err(HelperError::RollbackFailed(format!(
            "usable backup missing ({}; {})",
            backup.display(),
            describe_paths(current, &backup),
        )));
    }
    // 명시적 롤백: 백업 변조·부분 손상은 설치 전에 거부한다.
    // 사이드카가 없는 구버전 설치는 종전대로 진행한다.
    crate::verify_backup_hash(current)?;
    let local = synced_copy(&backup, current).map_err(|e| {
        HelperError::RollbackFailed(format!(
            "backup copy failed ({}): {e} (os={:?}) | {}",
            backup.display(),
            os_code(&e),
            describe_paths(current, &backup),
        ))
    })?;
    // 중단 상태(current 없음): 복사본을 그 자리로 옮기고 백업은 남긴다.
    if !current.exists() {
        replace_file(&local.0, current).map_err(|e| {
            HelperError::RollbackFailed(format!(
                "interrupted-state restore failed ({} -> {}): {e} (os={:?}) | {}",
                local.0.display(),
                current.display(),
                os_code(&e),
                describe_paths(current, &backup),
            ))
        })?;
        return Ok(());
    }
    // 빠른 경로: 잠겨 있지 않으면 덮어쓰기 rename으로 바로 복구.
    match replace_file(&local.0, current) {
        Ok(()) => Ok(()),
        Err(err) if cfg!(windows) && is_lock_error(&err) => {
            eprintln!(
                "restore: fast-path overwrite blocked (os={:?}), trying rename-away: {err}",
                os_code(&err)
            );
            restore_via_rename_away(current, &backup, local)
        }
        Err(err) => Err(HelperError::RollbackFailed(format!(
            "restore failed ({} -> {}): {err} (os={:?}) | {}",
            local.0.display(),
            current.display(),
            os_code(&err),
            describe_paths(current, &backup),
        ))),
    }
}

fn restore_via_rename_away(
    current: &Path,
    backup: &Path,
    local: PendingFile,
) -> Result<(), HelperError> {
    replace_via_rename_away(current, &local.0, replace_file).map_err(|err| {
        HelperError::RollbackFailed(format!(
            "restore rename-away failed: {err} (os={:?}) | {} | close the blocker and retry",
            os_code(&err),
            describe_paths(current, backup),
        ))
    })?;
    eprintln!(
        "restore: recovered {} from backup via rename-away",
        current.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovers_published_replacement_only_until_installation_is_acknowledged() {
        for acknowledged in [false, true] {
            let dir = std::env::temp_dir().join(format!(
                "qt6adb-update-transaction-{}-{acknowledged}",
                std::process::id()
            ));
            fs::create_dir(&dir).unwrap();
            let current = dir.join("app.exe");
            let replacement = dir.join("download.exe");
            fs::write(&current, b"previous").unwrap();
            fs::write(&replacement, b"replacement").unwrap();
            PreparedInstall::prepare(&current, &replacement, None)
                .unwrap()
                .commit_pending()
                .unwrap();
            assert!(crate::has_pending_install(&current).unwrap());
            assert_eq!(fs::read(&current).unwrap(), b"replacement");
            if acknowledged {
                crate::backup::confirm_install(&current).unwrap();
            }
            assert_eq!(
                crate::recover_interrupted_swap(&current).unwrap(),
                !acknowledged
            );
            let expected: &[u8] = if acknowledged {
                b"replacement"
            } else {
                b"previous"
            };
            assert_eq!(fs::read(&current).unwrap(), expected);
            assert!(!crate::has_pending_install(&current).unwrap());
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn pending_update_rejects_missing_or_unreadable_backup_checksum() {
        let dir =
            std::env::temp_dir().join(format!("qt6adb-backup-unreadable-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let current = dir.join("app.exe");
        let replacement = dir.join("download.exe");
        fs::write(&current, b"previous").unwrap();
        fs::write(&replacement, b"replacement").unwrap();
        PreparedInstall::prepare(&current, &replacement, None)
            .unwrap()
            .commit_pending()
            .unwrap();
        let sidecar = crate::backup_hash_path_for(&current);
        fs::remove_file(&sidecar).unwrap();
        assert!(crate::recover_interrupted_swap(&current).is_err());
        fs::create_dir(&sidecar).unwrap();
        assert!(crate::recover_interrupted_swap(&current).is_err());
        assert_eq!(fs::read(&current).unwrap(), b"replacement");
        assert_eq!(
            fs::read(crate::backup_path_for(&current)).unwrap(),
            b"previous"
        );
        assert!(crate::has_pending_install(&current).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn install_rename_failure_keeps_verified_backup_and_default_executable() {
        let dir =
            std::env::temp_dir().join(format!("qt6adb-commit-failure-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let current = dir.join("app.exe");
        let replacement = dir.join("new.exe");
        fs::write(&current, b"previous").unwrap();
        fs::write(&replacement, b"next").unwrap();
        let result = PreparedInstall::prepare(&current, &replacement, None)
            .unwrap()
            .commit_with(|staged, live| {
                assert_eq!(fs::read(staged).unwrap(), b"next");
                assert_eq!(fs::read(live).unwrap(), b"previous");
                assert_eq!(fs::read(backup_path_for(live)).unwrap(), b"previous");
                crate::verify_backup_hash(live).unwrap();
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            });
        assert!(matches!(result, Err(HelperError::ReplaceFailed(_))));
        assert_eq!(fs::read(&current).unwrap(), b"previous");
        assert_eq!(fs::read(&replacement).unwrap(), b"next");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn fallback_move_failure_restores_default_executable_immediately() {
        let dir =
            std::env::temp_dir().join(format!("qt6adb-fallback-failure-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let current = dir.join("app.exe");
        let next = dir.join("new.exe");
        fs::write(&current, b"previous").unwrap();
        fs::write(&next, b"next").unwrap();
        let mut moves = 0;
        let result = PreparedInstall::prepare(&current, &next, None)
            .unwrap()
            .commit_with(|_, live| {
                moves += 1;
                assert_eq!(live.exists(), moves == 1);
                Err(io::Error::from_raw_os_error(5))
            });
        assert_eq!(moves, 2);
        assert!(matches!(result, Err(HelperError::ReplaceFailed(_))));
        assert_eq!(fs::read(&current).unwrap(), b"previous");
        crate::verify_backup_hash(&current).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
