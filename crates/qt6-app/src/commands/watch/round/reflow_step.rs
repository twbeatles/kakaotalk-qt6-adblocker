//! 레이아웃 리플로우 적용 단계 (SRP: 기본 적용 경로만 담당).
//!
//! 헬퍼 생명주기(`ReflowRuntime`) 호출과 실패 기록이 이 모듈의 전부다.
//! 메뉴 판정·관찰·레거시 경로는 건드리지 않는다.

use super::super::session::WatchSession;

/// 레이아웃 리플로우 경로 (기본 적용 경로).
#[cfg(windows)]
pub fn run_reflow_step(session: &mut WatchSession, menu_round: bool) {
    let conflicts = qt6_win32::find_conflicting_mutators(std::process::id());
    let result = if conflicts.is_empty() {
        // 헬퍼 초기화 대기(최대 30초) 중에도 트레이를 펌프하고,
        // 트레이 종료·Ctrl+C면 초기화를 중단한다.
        let tray = &session.tray;
        session.reflow.ensure_running(
            session.pid,
            session.start,
            &session.paths.appdata_dir,
            || {
                if let Some((t, _)) = tray {
                    t.pump();
                }
                crate::runtime::WATCH_STOP.load(std::sync::atomic::Ordering::SeqCst)
                    || qt6_win32::quit_requested()
            },
        )
    } else {
        Err("다른 광고 차단기가 실행 중이므로 레이아웃 변경 중지".to_string())
    };
    let now = std::time::Instant::now();
    match result {
        Ok(()) => {
            session.reflow_retry.on_success(now);
            session.layout_error = None;
            session.last_status = "하단 광고 영역 제거 · 채팅 목록 확장 중".to_string();
        }
        Err(error) => record_reflow_failure(session, &error, now),
    }
    if menu_round && let Some((t, _)) = &session.tray {
        t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 레이아웃 정리 실패 기록.
///
/// 사용자 의도(`apply_mode`)는 바꾸지 않는다: 일시적 실패(GUI 지연, 메인
/// 콘텐츠 재생성)는 백오프로 다시 시도하고, 한도에 이르면 명시적 재적용까지
/// 멈춘다. 풍선은 첫 실패와 한도 도달 때만 띄운다 (재시도마다 알리지 않음).
#[cfg(windows)]
pub fn record_reflow_failure(session: &mut WatchSession, error: &str, now: std::time::Instant) {
    let _ = session.stop_reflow();
    let retry = session.reflow_retry.on_failure(now);
    session.last_status = match retry {
        Some(delay) => format!(
            "레이아웃 정리 중단: {error} · {}초 후 다시 시도",
            delay.as_secs()
        ),
        None => format!(
            "레이아웃 정리 중단: {error} · 재시도 한도 도달, 트레이 [지금 광고 적용]으로 다시 시도"
        ),
    };
    session.layout_error = Some(session.last_status.clone());
    qt6_app::log::log_event(&session.paths.log_file, &session.last_status);
    if (session.reflow_retry.failures() == 1 || retry.is_none())
        && let Some((t, _)) = &session.tray
    {
        t.notify("레이아웃 정리 실패", &session.last_status);
    }
}
