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
pub const UNVERIFIED_BUILD_STATUS: &str = "지원 확인되지 않은 카카오톡 빌드(업데이트됨?): 안전을 위해 관찰만 합니다 · 메뉴 [업데이트 확인]으로 새 차단기를 확인하세요";

/// 시작 풍선 둘째 줄: 아이콘 위치·조작을 처음 쓰는 사용자에게 알려준다.
/// (Windows 11은 새 트레이 아이콘을 숨겨진 아이콘(^)으로 넣는 경우가 많다.)
pub const TRAY_MENU_HINT: &str = "아이콘 클릭: 상태 보기 · 오른쪽 클릭: 메뉴";

/// 상주 시작 알림의 수준과 첫 줄.
#[cfg(windows)]
pub fn start_notice(
    pid: u32,
    suspended: bool,
    paused_by_user: bool,
    apply_mode: bool,
) -> (qt6_win32::NotifyLevel, &'static str) {
    // 시작 안내는 사용자가 요청한 응답이 아니므로 조용한 시간을 존중한다.
    use qt6_win32::NotifyLevel::{Background as Info, Warning};
    if pid == 0 {
        (
            Info,
            "카카오톡 실행 대기 중 · 카카오톡을 열면 자동으로 광고 영역을 정리합니다",
        )
    } else if suspended {
        (Warning, UNVERIFIED_BUILD_STATUS)
    } else if paused_by_user {
        (
            Info,
            "차단이 꺼진 상태로 시작했습니다. 메뉴 [차단 켜기]로 다시 켭니다",
        )
    } else if apply_mode {
        (Info, "백그라운드에서 광고를 감시·차단합니다")
    } else {
        (Info, "백그라운드에서 관찰 중입니다 (변경 없음)")
    }
}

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

    #[cfg(windows)]
    #[test]
    fn start_notice_warns_only_for_unverified_build() {
        use qt6_win32::NotifyLevel;
        let (level, text) = start_notice(0, true, false, true);
        assert_eq!(level, NotifyLevel::Background, "대기는 실패가 아니다");
        assert!(text.contains("대기"));
        let (level, text) = start_notice(42, true, false, true);
        assert_eq!(level, NotifyLevel::Warning);
        assert!(text.contains("[업데이트 확인]"), "다음 행동을 알려준다");
        let (_, text) = start_notice(42, false, true, false);
        assert!(text.contains("[차단 켜기]"));
        assert!(!TRAY_MENU_HINT.contains("--"));
    }

    #[test]
    fn session_mode_label_reflects_resolved_mode() {
        // 콘솔 없는 `--watch`는 트레이 상주이므로 "watch"가 아니다 (ISSUE-025).
        assert_eq!(session_mode_label(true, false), "tray");
        assert_eq!(session_mode_label(true, true), "tray");
        assert_eq!(session_mode_label(false, false), "watch");
        assert_eq!(session_mode_label(false, true), "watch-observe");
    }
}
