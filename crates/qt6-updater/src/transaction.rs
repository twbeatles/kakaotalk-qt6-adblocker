//! 원자적 교체 트랜잭션: 복사는 목적지 옆에서 완성된 뒤 rename으로 교체한다.
//!
//! 원본: `D:\twbeatles-repos\kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-updater/src/transaction.rs`, 커밋 `87e697f`, MIT)
//! 변경 없음 (로직 동일).

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{backup_path_for, sha256_file, HelperError};

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match fs::rename(source, destination) {
            Err(err)
                if cfg!(windows)
                    && matches!(err.raw_os_error(), Some(5 | 32 | 33))
                    && std::time::Instant::now() < deadline =>
            {
                // 종료 직후 자식이나 백신 스캔이 이미지 매핑을 잠시 잡을 수 있다.
                // 우회용 삭제는 절대 하지 않고 재시도한다.
                std::thread::sleep(std::time::Duration::from_millis(20));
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

/// 준비된 파일은 다운로드 위치와 무관하게 `current` 옆에 둔다.
/// commit 전 drop은 설치본을 건드리지 않는다.
pub struct PreparedInstall {
    current: PathBuf,
    replacement: PendingFile,
    backup: PendingFile,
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
        let backup =
            synced_copy(current, current).map_err(|e| HelperError::BackupFailed(e.to_string()))?;
        Ok(Self {
            current: current.to_path_buf(),
            replacement: local,
            backup,
        })
    }

    pub fn commit(self) -> Result<(), HelperError> {
        // 기존 백업을 먼저 지우지 않고 완성본을 게시한다.
        replace_file(&self.backup.0, &backup_path_for(&self.current))
            .map_err(|e| HelperError::BackupFailed(e.to_string()))?;
        // 같은 볼륨 교체: current를 지우거나 덮어쓰지 않고 교체한다.
        replace_file(&self.replacement.0, &self.current)
            .map_err(|e| HelperError::ReplaceFailed(e.to_string()))
    }
}

/// 구형 헬퍼가 남긴 깨진 설치본까지 복구한다. 호출 전에 앱을 먼저 멈춰야 한다.
pub fn restore_previous_version(current: &Path) -> Result<(), HelperError> {
    let backup = backup_path_for(current);
    if !backup.is_file() || fs::metadata(&backup).map_or(true, |m| m.len() == 0) {
        return Err(HelperError::RollbackFailed("usable backup missing".into()));
    }
    let local =
        synced_copy(&backup, current).map_err(|e| HelperError::RollbackFailed(e.to_string()))?;
    replace_file(&local.0, current).map_err(|e| HelperError::RollbackFailed(e.to_string()))?;
    // 재시도를 위해 백업은 남긴다.
    Ok(())
}
