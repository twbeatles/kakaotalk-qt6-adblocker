//! 단일 인스턴스 가드 (SRP: 변경 동작의 상호배제만 담당).

use super::exit::exit_code_for;

/// 변경 동작 전 단일 인스턴스 확보. 이미 실행 중이면 종료 코드 6.
pub fn guard_single_instance() {
    #[cfg(windows)]
    {
        match qt6_win32::InstanceMutex::acquire() {
            Ok(_guard) => {
                // 프로세스 종료까지 유지해야 하므로 의도적으로 해제하지 않는다.
                std::mem::forget(_guard);
            }
            Err(_) => {
                eprintln!("error: another instance is already running");
                eprintln!(
                    "hint: 상주 감시기(트레이)는 `--stop`으로 복원·종료한 뒤 다시 실행하세요"
                );
                exit_code_for(6);
            }
        }
    }
}

/// 상주 감시기 중지 요청 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopOutcome {
    /// 실행 중인 인스턴스가 없었다 (요청 파일을 남기지 않는다).
    NotRunning,
    /// 요청 후 인스턴스가 복원하고 종료했다.
    Stopped,
    /// 요청은 남겼지만 대기 시간 안에 종료를 확인하지 못했다.
    TimedOut,
}

/// 상주 감시기에 복원 후 종료를 요청하고, 단일 인스턴스 뮤텍스가 풀릴
/// 때까지 `wait`만큼 기다린다. `hold`면 확보한 뮤텍스를 프로세스 끝까지
/// 유지한다 (이어서 변경 작업을 하는 `--update` 등).
#[cfg(windows)]
pub fn stop_running_watcher(wait: std::time::Duration, hold: bool) -> std::io::Result<StopOutcome> {
    let keep = |guard: qt6_win32::InstanceMutex| {
        if hold {
            std::mem::forget(guard);
        }
    };
    if let Ok(guard) = qt6_win32::InstanceMutex::acquire() {
        keep(guard);
        return Ok(StopOutcome::NotRunning);
    }
    let paths = qt6_app::config::runtime_paths();
    std::fs::create_dir_all(&paths.appdata_dir)?;
    std::fs::write(paths.watch_stop_request(), b"stop-and-restore")?;
    let deadline = std::time::Instant::now() + wait;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let Ok(guard) = qt6_win32::InstanceMutex::acquire() {
            keep(guard);
            return Ok(StopOutcome::Stopped);
        }
        if std::time::Instant::now() >= deadline {
            return Ok(StopOutcome::TimedOut);
        }
    }
}
