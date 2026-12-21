//! 트레이 표시 스냅샷·툴팁 동기화 (SRP: 세션 → 표시 변환만 담당).
//!
//! 판정·적용은 건드리지 않고, 세션 카운터와 상태를 트레이 표시 형태로
//! 바꾸는 일만 한다.

use super::super::session::WatchSession;
#[cfg(windows)]
use super::super::session::policy::UNVERIFIED_BUILD_STATUS;
#[cfg(windows)]
use super::reflow_step::{FAILURE_BALLOON_AT, STALE_RESTORE_STATUS};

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
        last_status: session.last_status.clone(),
        layout_mode: !session.no_reflow,
        layout_active: session.reflow.is_holding() && session.layout_error.is_none(),
        update_available: session.update_available.clone(),
        waiting: session.pid == 0,
        suspended: session.suspended,
        notice: tray_notice(session),
        version: qt6_app::config::VERSION.to_string(),
    }
}

/// 사용자가 손써야 할 문제 한 줄 (없으면 `None`).
///
/// 우선순위: 설정·저장 실패 → 레이아웃 정리 실패·복원 미확인 → 이전 복원
/// 잔재 → 변경 보류(검증 실패·재생성 반복). 첫 일시 실패는 올리지 않는다:
/// 정리 실패 풍선과 같은 기준([`FAILURE_BALLOON_AT`])을 써서, 몇 초 뒤
/// 재시도로 성공할 일에 "확인 필요"를 띄우지 않는다.
#[cfg(windows)]
pub fn tray_notice(session: &WatchSession) -> Option<String> {
    if let Some(error) = &session.persistence_error {
        return Some(error.clone());
    }
    if let Some(error) = &session.layout_error {
        let failures = session.reflow_retry.failures();
        let transient =
            failures > 0 && failures < FAILURE_BALLOON_AT && !session.reflow_retry.halted();
        if !transient {
            return Some(error.clone());
        }
    }
    if session.last_status == STALE_RESTORE_STATUS {
        return Some(STALE_RESTORE_STATUS.to_string());
    }
    if session.suspended && session.pid != 0 && session.apply_mode {
        return Some(if session.engine.respawn_circuit_open {
            "광고 창이 반복해서 다시 생겨 숨김을 멈췄습니다. [지금 광고 정리]로 다시 시도하세요"
                .to_string()
        } else {
            UNVERIFIED_BUILD_STATUS.to_string()
        });
    }
    None
}

/// 트레이 툴팁 동기화 + 메뉴 표시 스냅샷 게시.
#[cfg(windows)]
pub fn sync_tooltip(session: &mut WatchSession) {
    let snapshot = tray_snapshot(session);
    qt6_win32::set_tray_snapshot(snapshot.clone());
    if let Some((t, _)) = &session.tray {
        t.set_visual(qt6_win32::tray_visual(&snapshot));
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
