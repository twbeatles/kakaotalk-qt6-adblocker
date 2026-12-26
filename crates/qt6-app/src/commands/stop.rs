//! 중지 요청 명령 (SRP: 상주 인스턴스에 복원 요청만 담당).
//!
//! 요청 후 상주 인스턴스가 실제로 종료했는지 확인해 결과를 보고한다.

use crate::runtime::exit_code_for;

/// 상주 감시기의 종료(레이아웃 복원 최대 15초 포함)를 기다리는 시간.
#[cfg(windows)]
pub const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(45);

pub fn run_stop() {
    #[cfg(windows)]
    {
        use crate::runtime::instance::{StopOutcome, stop_running_watcher};
        match stop_running_watcher(STOP_WAIT, false) {
            Ok(StopOutcome::NotRunning {
                reflow_pending: true,
            }) => {
                eprintln!(
                    "stop: 상주 감시기는 없지만 레이아웃 복원이 확인되지 않았습니다. --off로 복원 상태를 확인하세요."
                );
                exit_code_for(5);
            }
            Ok(StopOutcome::NotRunning {
                reflow_pending: false,
            }) => {
                println!("stop: 실행 중인 상주 감시기가 없습니다");
            }
            Ok(StopOutcome::Stopped { restored: true }) => {
                println!("stop: 상주 감시기가 복원 후 종료했습니다");
            }
            Ok(StopOutcome::Stopped { restored: false }) => {
                eprintln!(
                    "stop: 상주 감시기는 종료했지만 복원을 확인하지 못했습니다. 카카오톡을 재시작하면 원래 화면으로 돌아갑니다"
                );
                exit_code_for(5);
            }
            Ok(StopOutcome::TimedOut { .. }) => {
                eprintln!(
                    "stop: 요청을 보냈지만 {}초 안에 종료를 확인하지 못했습니다",
                    STOP_WAIT.as_secs()
                );
                exit_code_for(5);
            }
            Err(error) => {
                eprintln!("stop request failed: {error}");
                exit_code_for(5);
            }
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("error: stop requires Windows (Win32)");
        exit_code_for(2);
    }
}
