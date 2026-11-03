//! 업데이트 전역 상태·프로세스 간 락 (SRP: 중복 실행 방지만 담당).
//!
//! `try_begin_update`는 프로세스 내 단일 비행, `UpdateLock`은 프로세스 간
//! 락 파일(`%TEMP%/qt6adb-update.lock`)을 담당한다. 2시간 이상 된 락은
//! 죽은 프로세스의 잔재로 보고 회수한다.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::SystemTime;

use super::super::error::UpdateError;
use super::super::model::UPDATE_IN_PROGRESS;

pub fn try_begin_update() -> bool {
    UPDATE_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

pub fn end_update() {
    UPDATE_IN_PROGRESS.store(false, Ordering::SeqCst);
}

pub fn update_in_progress() -> bool {
    UPDATE_IN_PROGRESS.load(Ordering::SeqCst)
}

/// 프로세스 간 업데이트 락 (`%TEMP%/qt6adb-update.lock`).
/// 2시간 이상 된 락은 죽은 프로세스의 잔재로 보고 회수한다.
pub fn update_lock_path() -> PathBuf {
    std::env::temp_dir().join("qt6adb-update.lock")
}

fn lock_is_stale(path: &Path) -> bool {
    let age = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|d| d.as_secs())
        .unwrap_or(u64::MAX);
    age > 2 * 3600
}

/// 락 획득. 이미 진행 중이면 `Err`, 죽은 락이면 회수 후 `Ok(가드)`.
pub fn acquire_update_lock() -> Result<UpdateLock, UpdateError> {
    let path = update_lock_path();
    if path.exists() && !lock_is_stale(&path) {
        return Err(UpdateError::Message(
            "다른 업데이트가 이미 진행 중입니다.".into(),
        ));
    }
    // 죽은 락 회수 후 배타 생성.
    let _ = std::fs::remove_file(&path);
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut f) => {
            use std::io::Write as _;
            let _ = writeln!(f, "pid={}", std::process::id());
            Ok(UpdateLock { path })
        }
        Err(_) => Err(UpdateError::Message(
            "다른 업데이트가 이미 진행 중입니다.".into(),
        )),
    }
}

/// RAII 락 가드. drop 시 락 파일을 지운다.
pub struct UpdateLock {
    path: PathBuf,
}

impl UpdateLock {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 헬퍼에게 인계하는 경우: 가드를 해제하지 않고 경로만 넘긴다.
    /// 헬퍼가 교체 완료(또는 실패 확정) 시 락 파일을 지운다.
    pub fn leak(self) -> PathBuf {
        let path = self.path.clone();
        std::mem::forget(self);
        path
    }
}

impl Drop for UpdateLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_begin_update_is_single_flight() {
        end_update();
        assert!(try_begin_update());
        assert!(!try_begin_update());
        assert!(update_in_progress());
        end_update();
        assert!(!update_in_progress());
    }

    #[test]
    fn update_lock_is_exclusive_until_dropped() {
        // 전역 락 파일을 쓰므로 순차 수행한다 (병렬 테스트와 경합 방지).
        let guard = acquire_update_lock().expect("first lock");
        assert!(acquire_update_lock().is_err());
        drop(guard);
        let guard2 = acquire_update_lock().expect("reacquire after drop");
        drop(guard2);
    }
}
