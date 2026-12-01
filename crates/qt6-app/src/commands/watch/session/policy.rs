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

/// 로그오프·시스템 종료: 이 처리에서 돌아가면 OS가 프로세스를 끝내므로,
/// 적용 중인 레이아웃 헬퍼에 복원을 요청하고 짧게 기다린다. 다음 로그인에
/// "비정상 종료" 잔재로 남지 않게 한다.
#[cfg(windows)]
pub(crate) fn on_end_session() {
    // OS 종료가 임박했음을 메인 루프의 teardown에 알린다: 리플로우 복원
    // 대기를 단축해 유예 안에 결과 파일까지 기록한다.
    crate::runtime::WATCH_TERMINATING.store(true, std::sync::atomic::Ordering::SeqCst);
    let paths = qt6_app::config::runtime_paths();
    // 상태가 APPLIED면 헬퍼가 정리를 유지 중이다 (이 시점 기준의 "미복원").
    if qt6_app::reflow::detect_unclean_shutdown(&paths.appdata_dir).is_some() {
        qt6_app::reflow::nudge_stale_helper_to_restore(&paths.appdata_dir, Duration::from_secs(4));
    }
    qt6_app::log::log_event(&paths.log_file, "session ending: layout restore requested");
}
