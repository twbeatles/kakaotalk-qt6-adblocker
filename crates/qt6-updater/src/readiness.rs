//! 업데이트 준비 handshake (SRP: 새 버전의 생존 확인만 담당).
//!
//! 헬퍼가 소유한 디렉토리에서 준비 신호를 확인한다. 다른 프로세스의 준비
//! 파일이 이번 실행을 승인할 수 없다.

use std::process::Command;
use std::time::Duration;

use super::READY_FILE_ENV;
use super::env::sanitize_command_env;

/// 세션 초기화가 끝났으면 대기 없이 이벤트 루프로 진행한다.
pub const READINESS_DWELL: Duration = Duration::ZERO;

/// 업데이트 헬퍼에 세션 준비를 알린다. 프로파일·잠금·세션 초기화 후 호출한다.
/// 타깃이 없거나 미검증이면 변경 없는 대기/관찰 상태로도 준비 완료다.
/// 헬퍼는 신호 이후 250ms 생존을 확인하므로 신호 뒤 이벤트 처리를 계속한다.
/// 환경변수는 자식에게 전달되지 않도록 제거한다.
pub fn signal_update_readiness_if_requested() -> bool {
    signal_update_readiness_with_dwell(READINESS_DWELL)
}

fn signal_update_readiness_with_dwell(dwell: Duration) -> bool {
    let Ok(path) = std::env::var(READY_FILE_ENV) else {
        return false;
    };
    if path.is_empty() {
        return false;
    }
    if std::fs::write(&path, std::process::id().to_string()).is_err() {
        return false;
    }
    // Rust 2024: env mutation is unsafe (multi-threaded process-wide state).
    unsafe {
        std::env::remove_var(READY_FILE_ENV);
    }
    std::thread::sleep(dwell);
    true
}

/// 헬퍼가 소유한 디렉토리에서 준비 handshake를 확인한다.
/// 다른 프로세스의 준비 파일이 이번 실행을 승인할 수 없다.
pub(crate) fn launch_verified(cmd: &mut Command, timeout: Option<Duration>) -> Result<(), String> {
    let Some(timeout) = timeout else {
        return cmd.spawn().map(|_| ()).map_err(|e| e.to_string());
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("qt6adb-ready-{stamp}-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("ready");
    let result = (|| {
        sanitize_command_env(cmd);
        let mut child = cmd
            .env(READY_FILE_ENV, &path)
            .spawn()
            .map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + timeout;
        let mut acknowledged: Option<std::time::Instant> = None;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Err(format!("app exited before readiness: {status}")),
                Ok(None) => {}
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(err.to_string());
                }
            }
            if std::fs::read_to_string(&path)
                .ok()
                .is_some_and(|s| s == child.id().to_string())
            {
                let at = acknowledged.get_or_insert_with(std::time::Instant::now);
                if at.elapsed() >= Duration::from_millis(250) {
                    return Ok(());
                }
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("app readiness timed out".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_signal_contract() {
        // 환경변수가 없으면 즉시 false (평소 실행 무영향).
        unsafe {
            std::env::remove_var(READY_FILE_ENV);
        }
        assert!(!signal_update_readiness_with_dwell(Duration::ZERO));
        // 환경변수가 있으면 자기 pid 기록 + 변수 제거.
        let dir = std::env::temp_dir().join(format!("qt6adb-ready-ut-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("ready");
        let _ = std::fs::remove_file(&path);
        unsafe {
            std::env::set_var(READY_FILE_ENV, &path);
        }
        assert!(signal_update_readiness_with_dwell(Duration::ZERO));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            std::process::id().to_string()
        );
        assert!(std::env::var(READY_FILE_ENV).is_err());
        // 기록 실패(잘못된 경로)하면 false.
        unsafe {
            std::env::set_var(READY_FILE_ENV, "");
        }
        assert!(!signal_update_readiness_with_dwell(Duration::ZERO));
        unsafe {
            std::env::remove_var(READY_FILE_ENV);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 준비 파일을 기록하고 살아남는 자식은 승인된다 (프로덕션 경로).
    #[test]
    #[cfg(windows)]
    fn launch_verified_accepts_ready_child() {
        let mut cmd = Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            "[System.IO.File]::WriteAllText($env:QT6ADB_UPDATE_READY_FILE, \"$pid\"); Start-Sleep -Seconds 5",
        ]);
        assert!(launch_verified(&mut cmd, Some(Duration::from_secs(30))).is_ok());
    }

    /// 준비 없이 종료하는 자식은 롤백 사유(RelaunchFailed의 원인)가 된다.
    #[test]
    #[cfg(windows)]
    fn launch_verified_rejects_silent_exiting_child() {
        let mut cmd = Command::new("cmd");
        cmd.args(["/c", "exit 0"]);
        let err = launch_verified(&mut cmd, Some(Duration::from_secs(30))).unwrap_err();
        assert!(err.contains("app exited before readiness"), "{err}");
    }
}
