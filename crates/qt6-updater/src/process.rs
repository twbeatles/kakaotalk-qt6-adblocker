//! 프로세스 대기·이전 버전 재실행 (SRP: 교체 전후의 프로세스 수명만 담당).
//!
//! 교체 자체(파일 이동)는 `super::install`·`super::transaction`이 소유한다.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::env::sanitize_command_env;
use super::error::HelperError;

pub fn wait_for_process_exit(pid: u32, timeout: Duration) -> Result<(), HelperError> {
    if pid == 0 {
        return Ok(());
    }

    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };

        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) };
        let Ok(handle) = handle else {
            // 이미 종료된 프로세스.
            return Ok(());
        };
        if handle.is_invalid() {
            return Ok(());
        }

        let timeout_ms = timeout.as_millis().min(u32::MAX as u128) as u32;
        let wait_res = unsafe { WaitForSingleObject(handle, timeout_ms) };
        let _ = unsafe { CloseHandle(handle) };

        if wait_res == WAIT_OBJECT_0 {
            Ok(())
        } else if wait_res == WAIT_TIMEOUT {
            Err(HelperError::WaitTimeout(pid))
        } else {
            // 기타 반환값은 종료된 것으로 간주.
            Ok(())
        }
    }

    #[cfg(not(windows))]
    {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            std::thread::sleep(Duration::from_millis(50));
            // 비-Windows 테스트 스텁.
            break;
        }
        Ok(())
    }
}

/// 실패한 업데이트 후 이전 버전을 다시 시작해야 하는지.
/// 대기 시간 초과는 앱이 아직 실행 중이므로 복사본을 띄우면 안 된다.
pub fn should_relaunch_previous(err: &HelperError) -> bool {
    !matches!(
        err,
        HelperError::WaitTimeout(_) | HelperError::RollbackFailed(_)
    )
}

/// 프로세스가 살아있는지 (종료 확인용).
/// 대기 시간 초과 시점에 대상이 이미 죽었으면, 일반 실패와 같이 이전 버전을
/// 다시 시작해도 된다 (부모 종료 직후라 타이밍상 타임아웃이 날 수 있다).
pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        unsafe {
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let alive = process_alive_by_handle(handle);
            let _ = CloseHandle(handle);
            alive
        }
    }
    #[cfg(not(windows))]
    {
        true
    }
}

#[cfg(windows)]
fn process_alive_by_handle(handle: windows::Win32::Foundation::HANDLE) -> bool {
    use windows::Win32::System::Threading::GetExitCodeProcess;
    // STILL_ACTIVE (259): 종료 코드가 이것이면 아직 실행 중이다.
    const STILL_ACTIVE: u32 = 259;
    let mut code = 0u32;
    unsafe { GetExitCodeProcess(handle, &mut code).is_ok() && code == STILL_ACTIVE }
}

/// 재실행 직후 조기 종료를 감지하는 유예 시간.
/// spawn 성공 직후 죽는 바이너리를 "성공"으로 보고하지 않기 위함이다.
pub const RELAUNCH_EARLY_EXIT_GRACE: Duration = Duration::from_secs(2);

/// `current`(실패·롤백 후 이전 버전)를 시작한다.
/// 자식에게 handshake/부트로더 마커가 새지 않도록 환경을 살균한다.
///
/// spawn에 성공해도 유예 시간 안에 자식이 죽으면 `false`를 돌려준다.
/// 살아남은 자식은 그대로 두고 `true`를 돌려준다.
pub fn relaunch_previous(current: &Path, args: &[String]) -> bool {
    if !current.is_file() {
        return false;
    }
    let mut cmd = Command::new(current);
    cmd.args(args).stdin(std::process::Stdio::null());
    sanitize_command_env(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            eprintln!("relaunch: failed to start previous version: {err}");
            return false;
        }
    };
    let deadline = std::time::Instant::now() + RELAUNCH_EARLY_EXIT_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                eprintln!("relaunch: previous version exited early: {status}");
                return false;
            }
            Ok(None) => {}
            Err(err) => {
                eprintln!("relaunch: failed to poll previous version: {err}");
                return false;
            }
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    eprintln!(
        "relaunch: relaunched previous version {}",
        current.display()
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 즉시 죽는 이전 버전은 재실행 성공으로 보고하지 않는다.
    #[test]
    #[cfg(windows)]
    fn relaunch_reports_early_exit_as_failure() {
        let comspec =
            std::env::var("ComSpec").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into());
        assert!(!relaunch_previous(
            Path::new(&comspec),
            &["/c".to_string(), "exit 3".to_string()],
        ));
    }

    #[test]
    fn wait_timeout_alone_never_allows_relaunch() {
        assert!(!should_relaunch_previous(&HelperError::WaitTimeout(1)));
    }

    #[test]
    #[cfg(windows)]
    fn liveness_probe_rejects_reserved_pids() {
        assert!(!is_process_alive(0));
        assert!(!is_process_alive(u32::MAX));
    }

    #[test]
    #[cfg(windows)]
    fn liveness_probe_sees_current_process() {
        assert!(is_process_alive(std::process::id()));
    }

    /// 유예 시간을 넘겨 살아남은 이전 버전은 성공으로 보고한다.
    #[test]
    #[cfg(windows)]
    fn relaunch_reports_surviving_child_as_success() {
        let comspec =
            std::env::var("ComSpec").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into());
        // ping 6회 ≈ 5초 > 유예 2초. timeout.exe는 stdin 리다이렉션 시 즉시
        // 종료되므로(테스트 하네스 환경) ping을 쓴다.
        assert!(relaunch_previous(
            Path::new(&comspec),
            &[
                "/c".to_string(),
                "ping".to_string(),
                "-n".to_string(),
                "6".to_string(),
                "127.0.0.1".to_string(),
                ">".to_string(),
                "nul".to_string(),
            ],
        ));
    }
}
