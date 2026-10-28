//! 상주 중단 상태 (SRP: 드리프트 중단 전이 + 중단 신호만 담당).

#[cfg(windows)]
pub static WATCH_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
pub unsafe extern "system" fn watch_ctrl_handler(_event: u32) -> windows::core::BOOL {
    WATCH_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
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
    use super::next_suspend_state;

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
