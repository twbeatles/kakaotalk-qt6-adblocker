//! 관찰 전용 경로 (SRP: 변경 0건 — 판정·표시만 수행).
//!
//! 적용·복원·메뉴 부작용 없이 엔진 판정을 세션 표시 상태로 옮긴다.

use super::super::session::WatchSession;
use super::tray_sync::dropped_delta;

/// 관찰 전용 경로 (변경 0건).
#[cfg(windows)]
pub fn run_shadow_step(session: &mut WatchSession) {
    use qt6_win32::RealWin32;

    let backend = RealWin32::new();
    let rows = session
        .engine
        .shadow(&backend, session.pid, !session.suspended);
    let confirmed = rows.iter().filter(|r| r.decision == "CONFIRMED_AD").count();
    session.confirmed_last = confirmed as u32;
    let main_missing = session.engine.main_missing();
    if confirmed > 0 || main_missing || session.rounds.is_multiple_of(12) {
        let dropped = dropped_delta(session);
        println!(
            "watch round {}: confirmed_ads={confirmed} mutations=0 main_missing={main_missing} dropped_since_last={dropped} max_round_ms={}",
            session.rounds, session.max_round_ms,
        );
    }
    session.last_status = session.layout_error.clone().unwrap_or_else(|| {
        if main_missing {
            "관찰 중 · 메인 창 미식별(판정 보류) · 변경 0건".to_string()
        } else {
            format!("관찰 중 · 광고 {confirmed}건 · 변경 0건")
        }
    });
}
