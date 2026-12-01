//! 상주 중단 상태 (SRP: 드리프트 중단 전이 + 중단 신호만 담당).

#[cfg(windows)]
pub static WATCH_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// OS가 곧 프로세스를 끝내는 종료 이벤트(닫기·로그오프·종료)를 받았는지.
/// `teardown`은 이 플래그가 서 있으면 리플로우 복원 대기를 단축해 OS 유예
/// 안에 결과 파일까지 기록한다.
#[cfg(windows)]
pub static WATCH_TERMINATING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// 복원 응답 대기 선택: 강제 종료 중이면 짧게, 아니면 정상 대기.
/// 테스트 가능한 순수 함수로 분리했다.
pub fn teardown_restore_deadline(terminating: bool) -> std::time::Duration {
    if terminating {
        qt6_app::reflow::FORCED_CLOSE_WAIT
    } else {
        qt6_app::reflow::RESTORE_WAIT
    }
}

/// 콘솔 닫기·로그오프·종료 이벤트에서 처리기가 버티는 시간.
/// 처리기가 반환하면 OS가 곧바로 프로세스를 끝내므로, 그동안 메인 루프가
/// 복원(`teardown`)을 마치고 스스로 종료하게 한다 (OS 제한 약 5초 안).
#[cfg(windows)]
pub const CLOSE_EVENT_GRACE: std::time::Duration = std::time::Duration::from_millis(4500);

/// 반환하면 프로세스가 종료되는 콘솔 이벤트인가 (닫기·로그오프·종료).
pub fn is_terminating_console_event(event: u32) -> bool {
    // CTRL_CLOSE_EVENT=2, CTRL_LOGOFF_EVENT=5, CTRL_SHUTDOWN_EVENT=6
    matches!(event, 2 | 5 | 6)
}

#[cfg(windows)]
pub unsafe extern "system" fn watch_ctrl_handler(event: u32) -> windows::core::BOOL {
    WATCH_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
    if is_terminating_console_event(event) {
        WATCH_TERMINATING.store(true, std::sync::atomic::Ordering::SeqCst);
        // 복원이 끝나면 메인 스레드의 `process::exit`가 이 대기도 끝낸다.
        std::thread::sleep(CLOSE_EVENT_GRACE);
    }
    windows::core::BOOL(1)
}

/// 드리프트 중단 상태 전이 (테스트 가능 순수 함수).
///
/// 검증 실패 1회로 즉시 중단하고, 중단 중 연속 3회 성공해야 해제한다.
/// 일시적 읽기 실패(카카오톡 자체 업데이트 순간 등)가 세션 내내 달라붙지
/// 않으면서, 실제 드리프트에서는 보수적으로 유지된다.
pub fn next_suspend_state(suspended: bool, streak: u32, verified: bool) -> (bool, u32) {
    if !verified {
        return (true, 0);
    }
    if !suspended {
        return (false, 0);
    }
    let streak = streak.saturating_add(1);
    if streak >= 3 {
        (false, 0)
    } else {
        (true, streak)
    }
}

#[cfg(test)]
mod tests {
    use super::{is_terminating_console_event, next_suspend_state};

    #[test]
    fn only_close_logoff_shutdown_wait_for_teardown() {
        // Ctrl+C·Ctrl+Break는 프로세스를 끝내지 않으므로 기다리지 않는다.
        assert!(!is_terminating_console_event(0));
        assert!(!is_terminating_console_event(1));
        for event in [2, 5, 6] {
            assert!(is_terminating_console_event(event));
        }
    }

    #[test]
    fn teardown_deadline_is_short_only_on_forced_close() {
        // 강제 종료 경로의 대기는 OS 유예 안에 끝나야 한다.
        #[cfg(windows)]
        assert!(super::teardown_restore_deadline(true) <= super::CLOSE_EVENT_GRACE);
        assert_eq!(
            super::teardown_restore_deadline(true),
            qt6_app::reflow::FORCED_CLOSE_WAIT
        );
        assert_eq!(
            super::teardown_restore_deadline(false),
            qt6_app::reflow::RESTORE_WAIT
        );
    }

    #[test]
    fn suspend_latches_on_failure_and_releases_after_three_passes() {
        // 정상이면 중단 없음.
        assert_eq!(next_suspend_state(false, 0, true), (false, 0));
        // 실패 1회로 즉시 중단.
        assert_eq!(next_suspend_state(false, 0, false), (true, 0));
        // 중단 중 실패하면 streak 리셋.
        assert_eq!(next_suspend_state(true, 2, false), (true, 0));
        // 중단 중 성공이 쌓인다.
        assert_eq!(next_suspend_state(true, 0, true), (true, 1));
        assert_eq!(next_suspend_state(true, 1, true), (true, 2));
        // 연속 3회 성공에 해제.
        assert_eq!(next_suspend_state(true, 2, true), (false, 0));
        // saturating: 큰 streak도 해제된다.
        assert_eq!(next_suspend_state(true, u32::MAX, true), (false, 0));
    }
}
