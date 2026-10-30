//! 원자적 교체 트랜잭션: rename-rename 프로토콜.
//!
//! 원본: `kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-updater/src/transaction.rs`, 커밋 `87e697f`, MIT)
//! 변경점 (WinError 5 회귀 수정):
//! - 이전 방식(백업 복사 후 원본 위 덮어쓰기)은 실행 중이거나 막 종료된
//!   exe를 덮어쓸 때 Windows에서 `Access denied (os 5)` / 공유 위반
//!   (os 32/33)으로 실패했다. 롤백(덮어쓰기)도 같은 이유로 실패해 백업이
//!   남았다.
//! - 이제 설치된 exe를 백업 이름으로 옮기고(첫 이동), 새 exe를 그 자리로
//!   옮긴다(두 번째 이동). 실행 중인 exe는 덮어쓰기·삭제는 안 되지만 이름
//!   변경은 되므로, 누가 잡고 있든 교체가 성공한다. 첫 이동이 실패하면
//!   설치본은 그대로 남는다.
//! - 이전 시도가 남긴 낡은 백업은 덮어쓴다(삭제 후 이동).
//! - 두 이동 사이에서 중단되면(`current` 없음 + 백업 있음) 다음 실행이
//!   백업으로 복구한다 (`recover_interrupted_swap`).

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
                // 우회용 삭제는 절대 하지 않고 재시도한다.
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

/// 잠긴 파일 삭제/이동 시 공유 위반을 짧게 재시도한다.
fn remove_file_retry(path: &Path) -> io::Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match fs::remove_file(path) {
            Err(err)
                if cfg!(windows) && is_lock_error(&err) && std::time::Instant::now() < deadline =>
            {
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
        let backup = backup_path_for(&self.current);
        // 0. 낡은 백업은 덮어쓴다: 먼저 지운다. 디렉터리가 occupying 중이면
        //    여기서 BackupFailed로 끝나고 설치본은 그대로 남는다.
        if backup.exists() || backup.is_symlink() {
            if backup.is_dir() {
                return Err(HelperError::BackupFailed(format!(
                    "backup path is a directory, remove it manually: {} | {}",
                    backup.display(),
                    describe_paths(&self.current, &backup),
                )));
            }
            if let Err(err) = remove_file_retry(&backup) {
                // 이미 없는 경우는 경합이므로 계속 진행한다.
                if err.kind() != io::ErrorKind::NotFound {
                    return Err(HelperError::BackupFailed(format!(
                        "stale backup removal failed ({}): {err} (os={:?}) | {}",
                        backup.display(),
                        os_code(&err),
                        describe_paths(&self.current, &backup),
                    )));
                }
            }
        }
        // 1. 첫 이동: 설치본 -> 백업. 실행 중이어도 이름 변경은 되므로,
        //    누가 잡고 있든 성공해야 한다. 실패하면 설치본 그대로.
        if let Err(err) = replace_file(&self.current, &backup) {
            return Err(HelperError::BackupFailed(format!(
                "first move failed ({} -> {}): {err} (os={:?}) | {}",
                self.current.display(),
                backup.display(),
                os_code(&err),
                describe_paths(&self.current, &backup),
            )));
        }
        // 2. 두 번째 이동: 스테이징 -> 설치본. 이제 `current` 경로는 비어
        //    있으므로 덮어쓰기 잠금과 무관하게 성공해야 한다. 실패하면
        //    중단 상태(current 없음 + 백업 있음)로 남고, 다음 실행이
        //    `recover_interrupted_swap`으로 복구한다.
        if let Err(err) = replace_file(&self.replacement.0, &self.current) {
            return Err(HelperError::ReplaceFailed(format!(
                "second move failed ({} -> {}): {err} (os={:?}) | {} | next run recovers from backup",
                self.replacement.0.display(),
                self.current.display(),
                os_code(&err),
                describe_paths(&self.current, &backup),
            )));
        }
        // 교체 성공 직후 백업 해시를 기록한다. 차회 롤백·복구가 대조한다.
        // 실패해도 교체 자체는 유지한다 (경고만 남김).
        crate::record_backup_hash(&self.current);
        Ok(())
    }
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
    crate::verify_backup_hash(current, true)?;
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
    let trash = trash_path_beside(current);
    // 설치본(실행 중일 수 있음)을 trash 이름으로 옮긴다.
    if let Err(err) = replace_file(current, &trash) {
        return Err(HelperError::RollbackFailed(format!(
            "restore rename-away failed ({} -> {}): {err} (os={:?}) | {} | close the blocker and retry",
            current.display(),
            trash.display(),
            os_code(&err),
            describe_paths(current, backup),
        )));
    }
    // 백업 복사본을 설치본 자리로 옮긴다. 실패하면 trash를 되돌린다.
    if let Err(err) = replace_file(&local.0, current) {
        let _ = replace_file(&trash, current);
        return Err(HelperError::RollbackFailed(format!(
            "restore publish failed ({} -> {}): {err} (os={:?}) | {}",
            local.0.display(),
            current.display(),
            os_code(&err),
            describe_paths(current, backup),
        )));
    }
    // trash는 실행 중 이미지일 수 있어 삭제가 실패할 수 있다. 무시하고
    // 다음 sweep에 맡긴다.
    let _ = fs::remove_file(&trash);
    eprintln!(
        "restore: recovered {} from backup via rename-away",
        current.display()
    );
    Ok(())
}
