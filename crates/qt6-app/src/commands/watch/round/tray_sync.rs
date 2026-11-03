//! 트레이 표시 스냅샷·툴팁 동기화 (SRP: 세션 → 표시 변환만 담당).
//!
//! 판정·적용은 건드리지 않고, 세션 카운터와 상태를 트레이 표시 형태로
//! 바꾸는 일만 한다.

use super::super::session::WatchSession;

/// 세션에서 트레이 표시 스냅샷을 만든다.
#[cfg(windows)]
pub fn tray_snapshot(session: &WatchSession) -> qt6_win32::TraySnapshot {
    qt6_win32::TraySnapshot {
        enabled: session.apply_mode,
        startup: crate::commands::startup::login_startup_registered(),
        hook_degraded: session.hook_events.is_none(),
        rounds: session.rounds,
        confirmed_ads: session.confirmed_last,
        hidden_total: session.hidden_total,
        restore_failures: session.restore_failures,
        main_missing: session.engine.main_missing(),
        last_status: match &session.persistence_error {
            Some(error) => format!("{} · {error}", session.last_status),
            None => session.last_status.clone(),
        },
        layout_mode: !session.no_reflow,
        layout_active: session.reflow.is_holding() && session.layout_error.is_none(),
        update_available: session.update_available.clone(),
    }
}

/// 트레이 툴팁 동기화 + 메뉴 표시 스냅샷 게시.
#[cfg(windows)]
pub fn sync_tooltip(session: &mut WatchSession) {
    let snapshot = tray_snapshot(session);
    qt6_win32::set_tray_snapshot(snapshot.clone());
    if let Some((t, _)) = &session.tray {
        let tip = qt6_win32::tray_tooltip(&snapshot);
        if tip != session.last_tooltip {
            session.last_tooltip = tip.clone();
            t.set_tooltip(&tip);
        }
    }
}

/// 후크 큐에서 지금까지 버려진 알림 수의 증가분.
/// 주기 로그용으로 호출하고, 호출 시점의 누적값을 세션에 기록한다.
#[cfg(windows)]
pub fn dropped_delta(session: &mut WatchSession) -> usize {
    let now = qt6_win32::dropped_count();
    let delta = now.saturating_sub(session.last_dropped);
    session.last_dropped = now;
    delta
}
