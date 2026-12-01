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

/// 락 파일에 기록된 소유자 pid가 살아있는지. 형식이 깨졌으면 `None`
/// (알 수 없음 → 기존 mtime 규칙을 따른다).
fn lock_owner_alive(path: &Path) -> Option<bool> {
    let first = std::fs::read_to_string(path).ok()?;
    let pid: u32 = first
        .lines()
        .next()?
        .trim()
        .strip_prefix("pid=")?
        .trim()
        .parse()
        .ok()?;
    Some(owner_process_alive(pid))
}

#[cfg(windows)]
fn owner_process_alive(pid: u32) -> bool {
    qt6_win32::is_process_alive(pid as i64)
}

#[cfg(not(windows))]
fn owner_process_alive(_pid: u32) -> bool {
    // 소유자 확인 불가: 기존 mtime 규칙을 따른다.
    true
}

/// 락 획득. 이미 진행 중이면 `Err`, 죽은 락이면 회수 후 `Ok(가드)`.
pub fn acquire_update_lock() -> Result<UpdateLock, UpdateError> {
    let path = update_lock_path();
    if path.exists() {
        // 죽은 소유자의 락은 즉시 회수한다: 스테이징 중 크래시 뒤에도
        // 최대 2시간 대기가 생기지 않는다. 소유자 불명(형식 파손 등)이면
        // 기존 mtime 규칙을 따른다.
        let owner_dead = lock_owner_alive(&path).is_some_and(|alive| !alive);
        if !owner_dead && !lock_is_stale(&path) {
            return Err(UpdateError::Message(
                "다른 업데이트가 이미 진행 중입니다.".into(),
            ));
        }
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

    /// 전역 락 파일(`%TEMP%/qt6adb-update.lock`)을 공유하므로 파일 기반
    /// 테스트는 직렬화한다 (병렬 테스트 간 경합 방지).
    static FILE_TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn serial_file_test() -> std::sync::MutexGuard<'static, ()> {
        FILE_TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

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
        let _serial = serial_file_test();
        let guard = acquire_update_lock().expect("first lock");
        assert!(acquire_update_lock().is_err());
        drop(guard);
        let guard2 = acquire_update_lock().expect("reacquire after drop");
        drop(guard2);
    }

    #[test]
    #[cfg(windows)]
    fn dead_owner_lock_is_reclaimed_without_two_hour_wait() {
        let _serial = serial_file_test();
        // pid=0은 절대 살아있지 않으므로 죽은 소유자 시나리오가 된다.
        std::fs::write(update_lock_path(), "pid=0\n").expect("seed dead lock");
        let guard = acquire_update_lock().expect("reclaim dead owner lock");
        // 회수된 락은 살아있는 소유자로 기록되어 다시 차단된다.
        assert!(acquire_update_lock().is_err());
        assert!(!lock_is_stale(&update_lock_path()));
        drop(guard);
    }

    #[test]
    fn unparsable_lock_falls_back_to_mtime_rule() {
        let _serial = serial_file_test();
        std::fs::write(update_lock_path(), "깨진 내용\n").expect("seed corrupt lock");
        // 소유자 불명 + 방금 생성 → 진행 중으로 보고 거부된다.
        assert!(acquire_update_lock().is_err());
        let _ = std::fs::remove_file(update_lock_path());
    }
}
