//! 셸 연동: 외부 열기·셸 준비 대기·아이콘 재시도 (SRP: Explorer 타이밍만 담당).

use std::time::{Duration, Instant};

/// 파일·URL을 셸 기본 동작으로 연다.
pub fn shell_open(target: &str) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    result.0 as usize > 32
}

/// 셸 준비 대기 (테스트 주입 가능 핵). 연속 `required_hits`회 준비 확인 시 통과.
pub fn wait_for_shell_ready_with(
    timeout: Duration,
    poll: Duration,
    required_hits: u32,
    mut is_ready: impl FnMut() -> bool,
    mut sleep_fn: impl FnMut(Duration),
    mut elapsed: impl FnMut() -> Duration,
) -> bool {
    let timeout = timeout.max(Duration::ZERO);
    let poll = poll.max(Duration::from_millis(50));
    let required_hits = required_hits.max(1);
    let mut hits = 0u32;
    while elapsed() < timeout {
        if is_ready() {
            hits += 1;
            if hits >= required_hits {
                return true;
            }
        } else {
            hits = 0;
        }
        sleep_fn(poll);
    }
    is_ready()
}

/// `Shell_TrayWnd`가 뜰 때까지 기다린다 (로그인 직후 레이스 완화).
pub fn wait_for_shell_ready(timeout: Duration, poll: Duration) -> bool {
    if shell_tray_present() {
        return true;
    }
    let start = Instant::now();
    wait_for_shell_ready_with(
        timeout,
        poll,
        2,
        shell_tray_present,
        std::thread::sleep,
        || start.elapsed(),
    )
}

pub fn shell_tray_present() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }
        .ok()
        .is_some_and(|hwnd| !hwnd.0.is_null())
}

/// `NIM_ADD` 재시도 간격. 로그인 직후 탐색기 미준비용 지수 백오프.
pub fn nim_add_retry_delays() -> &'static [Duration] {
    const DELAYS: &[Duration] = &[
        Duration::from_millis(100),
        Duration::from_millis(250),
        Duration::from_millis(500),
    ];
    DELAYS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_wait_requires_consecutive_hits() {
        let mut calls = 0u32;
        let mut now = Duration::ZERO;
        let ok = wait_for_shell_ready_with(
            Duration::from_secs(2),
            Duration::from_millis(100),
            2,
            || {
                calls += 1;
                calls >= 2
            },
            |_| {},
            || {
                now += Duration::from_millis(100);
                now
            },
        );
        assert!(ok);
        assert!(calls >= 2);
    }

    #[test]
    fn shell_wait_resets_hits_after_gap() {
        let states = [false, true, false, true, true];
        let mut index = 0usize;
        let mut now = Duration::ZERO;
        let ok = wait_for_shell_ready_with(
            Duration::from_secs(2),
            Duration::from_millis(100),
            2,
            || {
                let ready = states.get(index).copied().unwrap_or(true);
                index += 1;
                ready
            },
            |_| {},
            || {
                now += Duration::from_millis(100);
                now
            },
        );
        assert!(ok);
        assert_eq!(index, 5);
    }
}
