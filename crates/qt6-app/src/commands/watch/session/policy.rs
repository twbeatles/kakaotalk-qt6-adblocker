//! 세션 시작 정책·종료 훅 (SRP: 시작 전 판정과 OS 종료 처리만 담당).
//!
//! 차단 의도 결정·트레이 재시도 판정·로그오프 복원 요청이 이 모듈의 전부다.
//! 상주 루프·타깃 재탐색은 건드리지 않는다.

use std::time::{Duration, Instant};

/// 이번 세션의 차단 의도.
///
/// 트레이 상주는 영속 의도(`persisted`)를 따르고, `--shadow`(`cli_apply`
/// 거짓)는 언제나 관찰만 한다. 콘솔 실행은 사용자가 명시한 CLI를 따른다.
pub fn resolve_apply_mode(cli_apply: bool, tray_mode: bool, persisted: bool) -> bool {
    if tray_mode {
        cli_apply && persisted
    } else {
        cli_apply
    }
}

/// 세션 시작 로그용 모드 표기.
///
/// `begin` 호출 시점의 해석된 값(`tray_mode`, `shadow`)을 그대로 반영한다.
/// CLI 플래그(`cli.tray`/`cli.watch`)를 직접 읽으면 콘솔 없는 `--watch`
/// 실행이 트레이 상주임에도 `watch`로 찍힌다 (ISSUE-025).
pub fn session_mode_label(tray_mode: bool, shadow: bool) -> &'static str {
    if tray_mode {
        "tray"
    } else if shadow {
        "watch-observe"
    } else {
        "watch"
    }
}

/// 대기 중 상태 문구 (툴팁·풍선).
pub const WAITING_STATUS: &str = "카카오톡 실행 대기 중";

/// 지원 확인되지 않은 카카오톡 빌드 (해시 핀 불일치) 상태 문구.
///
/// 카카오톡은 로그인 직후 스스로 업데이트하고 재시작하는 일이 잦다. 이때
/// 상주 차단기는 관찰 모드로만 남으므로, 조용히 멈춘 것처럼 보이지 않게
/// 로그·풍선·툴팁에 같은 문구로 알린다.
pub const UNVERIFIED_BUILD_STATUS: &str =
    "지원 확인되지 않은 카카오톡 빌드(업데이트됨?): 관찰만 합니다 · 차단기 업데이트 필요";

/// 트레이 재시도 시점이 됐는가 (시각 주입으로 검사한다).
pub fn tray_retry_due(next: Option<Instant>, now: Instant) -> bool {
    next.is_some_and(|at| now >= at)
}

/// Shared by active and target-absent rounds. No target lookup is required.
pub fn retry_tray_with<T>(
    tray: &mut Option<T>,
    next: &mut Option<Instant>,
    now: Instant,
    shell_ready: impl FnOnce() -> bool,
    install: impl FnOnce() -> Result<T, String>,
) -> Result<bool, String> {
    if tray.is_some() {
        *next = None;
        return Ok(false);
    }
    if !tray_retry_due(*next, now) {
        return Ok(false);
    }
    *next = Some(now + Duration::from_secs(60));
    if !shell_ready() {
        return Ok(false);
    }
    *tray = Some(install()?);
    *next = None;
    Ok(true)
}

/// 트레이 메시지 펌프에서 복원을 중복 대기하지 않고 워치 루프를 깨운다.
#[cfg(windows)]
pub(crate) fn on_end_session() {
    crate::runtime::mark_watch_terminating();
    // Windows can end the process after this callback returns. Wake the
    // helper before handing the remaining budget to the watch loop.
    let paths = qt6_app::config::runtime_paths();
    let _ = qt6_app::reflow::state::request_helper_restore(&paths.appdata_dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_mode_label_reflects_resolved_mode() {
        // 콘솔 없는 `--watch`는 트레이 상주이므로 "watch"가 아니다 (ISSUE-025).
        assert_eq!(session_mode_label(true, false), "tray");
        assert_eq!(session_mode_label(true, true), "tray");
        assert_eq!(session_mode_label(false, false), "watch");
        assert_eq!(session_mode_label(false, true), "watch-observe");
    }
}
