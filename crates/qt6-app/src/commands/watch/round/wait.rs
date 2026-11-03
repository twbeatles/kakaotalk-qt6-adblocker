//! 이벤트 대기·디바운스 (SRP: 한 틱의 대기 조건만 담당).
//!
//! 후크 이벤트 또는 주기 재평가 시점이면 `true`를 돌려준다.

use super::super::session::WatchSession;

/// 후크 폴백 시 틱 사이 대기 하한. 후크가 없으면 블로킹 수단이 없으므로
/// 다음 주기까지 바쁘게 돌지 않게 한다 (PERF-001).
#[cfg(windows)]
pub const FALLBACK_IDLE_MS: u64 = 50;

/// 이벤트 대기 (디바운스): 후크 이벤트 또는 주기 재평가 시점이면 true.
#[cfg(windows)]
pub fn wait_for_event(session: &WatchSession) -> bool {
    // 몰려든 이벤트를 비우고 최신 힌트만 남긴다.
    let got_event = session
        .hook_events
        .as_ref()
        .map(|rx| {
            let mut any = false;
            while rx.try_recv().is_ok() {
                any = true;
            }
            any
        })
        .unwrap_or(false)
        || session.hook_events.as_ref().is_some_and(|rx| {
            rx.recv_timeout(std::time::Duration::from_millis(200))
                .is_ok()
        });
    let interval = if session.pid == 0 {
        session.tick_ms.min(1000)
    } else {
        session.tick_ms
    };
    let due_full = session.last_full.elapsed().as_millis() as u64 >= interval;
    if !got_event && !due_full {
        // 후크 없음 + 미도래: 블로킹 없이 즉시 복귀하면 바쁜 루프가 되므로
        // 최소 대기로 CPU를 양보한다.
        if session.hook_events.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(FALLBACK_IDLE_MS));
        }
        return false;
    }
    // 디바운스: 몰려든 이벤트를 한 번의 스냅샷으로 합친다.
    std::thread::sleep(std::time::Duration::from_millis(
        qt6_engine::DEBOUNCE_MS.min(session.tick_ms),
    ));
    true
}
