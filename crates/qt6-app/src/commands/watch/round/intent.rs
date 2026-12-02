//! 사용자 차단 의도 영속화·복원 기록 저장 (SRP).
//!
//! 트레이 메뉴·라운드 단계가 사용자 의도(`apply_mode`)를 바꿀 때 거치는
//! 유일한 통로다. 런타임 실패는 이 값을 바꾸지 않는다.

use super::super::session::WatchSession;

/// 사용자 차단 의도를 바꾸고 영속 저장한다.
///
/// 트레이 메뉴(켜기/끄기·복원·1회 적용)만 호출한다. 런타임 실패는 이 값을
/// 바꾸지 않는다. 저장값은 로그인 자동 시작·업데이트 후 재실행이 따른다.
#[cfg(windows)]
pub fn set_blocking_intent(session: &mut WatchSession, enabled: bool) {
    session.apply_mode = enabled;
    session.persistence_error =
        crate::commands::startup::persist_blocking_intent_to(&session.paths, enabled)
            .err()
            .map(|error| format!("설정 저장 실패: {error}"));
    if let Some(error) = &session.persistence_error {
        qt6_app::log::log_event(&session.paths.log_file, error);
        if let Some((tray, _)) = &session.tray {
            tray.notify("설정 저장 실패", "이번 실행에는 반영됐지만 다음 실행에는 유지되지 않을 수 있습니다. 로그를 확인하세요.");
        }
    }
}

#[cfg(windows)]
pub fn persist_journal(session: &mut WatchSession) -> bool {
    if let Err(error) = session.engine.save_journal(&session.paths.journal_file) {
        report_journal_error(session, &error.to_string());
        return false;
    }
    true
}

#[cfg(windows)]
pub(super) fn report_journal_error(session: &mut WatchSession, error: &str) {
    let message = format!("복원 기록 저장 실패: {error}");
    qt6_app::log::log_event(&session.paths.log_file, &message);
    if let Some((tray, _)) = &session.tray {
        tray.notify("복원 기록 저장 실패", &message);
    }
    session.persistence_error = Some(message);
}
