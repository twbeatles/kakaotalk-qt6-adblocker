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
                exit_code_for(6);
            }
        }
    }
}
