//! 레거시 외부 은닉 경로 (`--no-reflow`, SRP).
//!
//! 리플로우(레이아웃 정리) 없이 창 숨김만 수행한다. 리스폰 회로·저널·
//! 카운터 갱신은 이 모듈이 소유한다.

use super::super::session::WatchSession;
use super::intent::persist_journal;

/// 레거시 외부 은닉 경로 (`--no-reflow`).
///
/// 반환 `true`면 리스폰 회로가 열려 이번 라운드를 건너뛰어야 한다
/// (원본의 `continue`와 동일 — 툴팁 동기화도 건너뛴다).
#[cfg(windows)]
pub fn run_legacy_apply_step(session: &mut WatchSession, menu_round: bool) -> bool {
    use qt6_win32::RealWin32;

    if session.suspended || !session.apply_mode || session.pid == 0 {
        return true;
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let probe = RealWin32::new();
    session
        .engine
        .detect_respawns(&probe, session.pid, session.start, now_ms);
    if session.engine.respawn_circuit_open {
        println!("watch: respawn circuit open — mutations suspended");
        session.suspended = true;
        persist_journal(session);
        return true;
    }
    let conflicts = qt6_win32::find_conflicting_mutators(std::process::id());
    session.engine.conflicting_mutator = !conflicts.is_empty();
    let mut backend = RealWin32::new();
    let outcome = session
        .engine
        .apply(&mut backend, session.pid, session.start, true);
    session.hidden_total = session
        .hidden_total
        .saturating_add(outcome.hidden.len() as u32);
    if outcome.mutations > 0 {
        if !persist_journal(session) {
            let _ = session
                .engine
                .restore(&mut backend, session.pid, session.start);
            session.suspended = true;
            return true;
        }
        println!(
            "watch round {}: hidden={:?} denied={:?}",
            session.rounds, outcome.hidden, outcome.denied
        );
    }
    session.last_status = format!("차단 중 · 이번 라운드 숨김 {}건", outcome.hidden.len());
    if menu_round && session.tray.is_some() {
        // 메뉴에서 시작한 라운드: 결과를 풍선으로 피드백한다.
        if let Some((t, _)) = &session.tray {
            t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
        }
    }
    false
}
