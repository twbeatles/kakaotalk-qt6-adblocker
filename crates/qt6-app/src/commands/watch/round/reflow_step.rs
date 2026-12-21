//! 레이아웃 리플로우 적용 단계 (SRP: 기본 적용 경로만 담당).
//!
//! 헬퍼 생명주기(`ReflowRuntime`) 호출과 실패 기록이 이 모듈의 전부다.
//! 메뉴 판정·관찰·레거시 경로는 건드리지 않는다.

use super::super::session::WatchSession;

/// 카카오톡 메인 창 제목 (헬퍼 `scan_main_window`와 같은 기준).
pub const MAIN_WINDOW_TITLE: &str = "카카오톡";

/// 메인 창이 아직 화면에 없을 때의 상태 문구 (실패가 아니다).
pub const MAIN_WINDOW_WAIT_STATUS: &str = "카카오톡 창이 열리면 하단 광고 영역을 정리합니다";

/// `WS_MINIMIZE`: 최소화된 창 (가시성 플래그는 그대로 켜져 있다).
const WS_MINIMIZE: u32 = 0x2000_0000;

/// 화면에 보이는 카카오톡 메인 창 수.
///
/// 헬퍼의 판정(소유자 없는 최상위 · 제목 `카카오톡` · 클래스 `Qt6…QWindowIcon`)에
/// 가시성을 더한다. 로그인 자동 시작(`-bystartup`) 직후 카카오톡은 창 없이
/// 알림 영역에만 떠 있어, 이때 헬퍼를 띄우면 "Expected one verified main
/// window"로 실패하고 재시도 백오프를 헛되이 소진했다.
/// 최소화된 창도 제외한다: Qt가 레이아웃을 갱신하지 않아 적용 후 지오메트리
/// 검증이 매번 실패하고 재시도 한도를 소진했다 (창을 되살리면 바로 적용된다).
pub fn visible_main_window_count(backend: &impl qt6_win32::Win32Backend, pid: u32) -> usize {
    backend
        .enum_top_windows()
        .into_iter()
        .filter_map(|hwnd| backend.window_detail(hwnd))
        .filter(|w| {
            w.pid == pid
                && w.owner == 0
                && w.visible
                && w.style & WS_MINIMIZE == 0
                && w.title == MAIN_WINDOW_TITLE
                && w.class_name.starts_with("Qt6")
                && w.class_name.ends_with("QWindowIcon")
        })
        .count()
}

/// 레이아웃 리플로우 경로 (기본 적용 경로).
#[cfg(windows)]
pub fn run_reflow_step(session: &mut WatchSession, menu_round: bool) {
    // 정리를 유지 중이 아니고 메인 창도 아직 없으면 기다린다: 실패로 세지
    // 않으므로 창이 열리는 즉시(후크 이벤트·주기 재평가) 바로 적용된다.
    if !session.reflow.is_holding()
        && visible_main_window_count(&qt6_win32::RealWin32::new(), session.pid) != 1
    {
        session.last_status = MAIN_WINDOW_WAIT_STATUS.to_string();
        if menu_round && let Some((t, _)) = &session.tray {
            t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
        }
        return;
    }
    if !session.reflow.is_holding()
        && qt6_app::reflow::detect_unclean_shutdown(&session.paths.appdata_dir).is_some()
    {
        let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
        if !qt6_app::reflow::prune_superseded_stale_state(&session.paths.appdata_dir, live.as_ref())
        {
            // 같은 세대의 확정 실패(절전 복귀 뒤 메인 콘텐츠 재생성 등)는 헬퍼의
            // 적용 전 게이트(숨겨진 Loader·모호한 후보 거부)에 맡겨 다시 시도한다.
            if qt6_app::reflow::settled_failure_for_generation(
                &session.paths.appdata_dir,
                session.pid,
                session.start,
            ) {
                qt6_app::log::log_event(
                    &session.paths.log_file,
                    "reflow: 같은 카카오톡의 이전 복원 실패 잔재 · 적용 전 검증으로 재시도",
                );
            } else {
                session.last_status = STALE_RESTORE_STATUS.to_string();
                return;
            }
        }
    }
    let was_holding = session.reflow.is_holding();
    let conflicts = qt6_win32::find_conflicting_mutators(std::process::id());
    let result = if conflicts.is_empty() {
        // 헬퍼 초기화 대기(최대 30초) 중에도 트레이를 펌프하고,
        // 트레이 종료·Ctrl+C면 초기화를 중단한다.
        let tray = &session.tray;
        session.reflow.ensure_running(
            session.pid,
            session.start,
            || crate::runtime::reflow_image_pins(&session.profile, session.pid),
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
    if crate::runtime::WATCH_STOP.load(std::sync::atomic::Ordering::SeqCst)
        || qt6_win32::quit_requested()
        || qt6_app::reflow::stop_requested(&session.paths.appdata_dir)
    {
        return;
    }
    let now = std::time::Instant::now();
    match result {
        Ok(()) => {
            let recovered = session.layout_error.is_some();
            let announced = session.reflow_retry.failures() >= FAILURE_BALLOON_AT;
            session.reflow_retry.on_success(now);
            session.layout_error = None;
            session.last_status = "하단 광고 영역 제거 · 채팅 목록 확장 중".to_string();
            if !was_holding {
                qt6_app::log::log_event(
                    &session.paths.log_file,
                    "reflow: layout verified by helper",
                );
            }
            if recovered {
                qt6_app::log::log_event(&session.paths.log_file, "레이아웃 정리 재시도 성공");
                // 실패 풍선을 띄웠다면 회복도 알린다 (실패만 보고 끝나지 않게).
                if announced
                    && !menu_round
                    && let Some((t, _)) = &session.tray
                {
                    t.notify_with(
                        qt6_win32::NotifyLevel::Background,
                        "카카오톡 Qt6 광고 차단기",
                        "레이아웃 정리 완료 (재시도 성공)",
                    );
                }
            }
        }
        Err(error)
            if qt6_app::reflow::main_content_absent(&error)
                && session.reflow_retry.on_absent(now) =>
        {
            record_main_content_absent(session)
        }
        Err(error) => record_reflow_failure(session, &error, now),
    }
    if menu_round && let Some((t, _)) = &session.tray {
        t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 이전 실행의 레이아웃 복원을 확인하지 못해 새 변경을 보류할 때의 문구.
/// 사용자 조치(카카오톡 재시작)가 필요하므로 트레이에 "확인 필요"로 올린다.
pub const STALE_RESTORE_STATUS: &str =
    "이전 레이아웃 복원을 확인하지 못했습니다. 카카오톡을 재시작하세요.";

/// 메인 콘텐츠가 없는 화면(카카오톡 잠금·로그인 등)일 때의 상태 문구.
pub const MAIN_CONTENT_ABSENT_STATUS: &str =
    "카카오톡 메인 화면이 아닙니다 (잠금·로그인 등) · 화면이 돌아오면 다시 정리합니다";

/// 메인 콘텐츠 부재 대기 기록 (실패로 세지 않는다, [`qt6_app::reflow::ABSENT_RECHECK`]
/// 뒤 다시 확인). 로그는 연속 부재의 첫 번째에만 남긴다.
#[cfg(windows)]
fn record_main_content_absent(session: &mut WatchSession) {
    let _ = session.stop_reflow();
    session.last_status = MAIN_CONTENT_ABSENT_STATUS.to_string();
    if session.reflow_retry.absent_streak() == 1 {
        qt6_app::log::log_event(
            &session.paths.log_file,
            &format!(
                "reflow: 메인 콘텐츠 없음(잠금·로그인 등) · {}초마다 다시 확인",
                qt6_app::reflow::ABSENT_RECHECK.as_secs()
            ),
        );
    }
}

/// 이 횟수만큼 연속 실패해야 실패 풍선을 띄운다.
///
/// 첫 시도는 레이아웃이 자리 잡기 전이라 지오메트리 검증이 일시적으로
/// 실패하고 5초 뒤 재시도에서 성공하는 일이 잦다. 첫 실패에 "레이아웃 정리
/// 실패" 풍선을 띄우면 실제로는 정리됐는데 오류만 본 것처럼 된다.
pub const FAILURE_BALLOON_AT: u32 = 2;

/// 레이아웃 정리 실패 기록.
///
/// 사용자 의도(`apply_mode`)는 바꾸지 않는다: 일시적 실패(GUI 지연, 메인
/// 콘텐츠 재생성)는 백오프로 다시 시도하고, 한도에 이르면 명시적 재적용까지
/// 멈춘다. 풍선은 연속 실패가 [`FAILURE_BALLOON_AT`]에 이를 때와 한도 도달
/// 때만 띄운다 (일시적 첫 실패·재시도마다 알리지 않음). 로그는 매번 남긴다.
#[cfg(windows)]
pub fn record_reflow_failure(session: &mut WatchSession, error: &str, now: std::time::Instant) {
    let _ = session.stop_reflow();
    let retry = session.reflow_retry.on_failure(now);
    // 풍선·메뉴에는 사용자 문구만 보인다. 헬퍼 원문(영문 진단·exit 코드)은
    // 아래 로그에 남겨 문의 대응에 쓴다.
    let raw = error;
    let error = qt6_app::reflow::friendly_failure(raw);
    session.last_status = match retry {
        Some(delay) => format!(
            "레이아웃 정리 중단: {error} · {}초 후 다시 시도",
            delay.as_secs()
        ),
        None => format!(
            "레이아웃 정리 중단: {error} · 재시도 한도 도달, 트레이 [지금 광고 정리]로 다시 시도"
        ),
    };
    session.layout_error = Some(session.last_status.clone());
    // 한도 도달 여부 판단용으로 실패 횟수와 중단 상태를 함께 남긴다.
    qt6_app::log::log_event(
        &session.paths.log_file,
        &format!(
            "{} (failures={} halted={} detail={raw})",
            session.last_status,
            session.reflow_retry.failures(),
            session.reflow_retry.halted(),
        ),
    );
    if (session.reflow_retry.failures() == FAILURE_BALLOON_AT || retry.is_none())
        && let Some((t, _)) = &session.tray
    {
        t.warn("레이아웃 정리 실패", &session.last_status);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use qt6_core::{Rect, WindowNode};
    use qt6_win32::FakeWin32;

    fn window(
        hwnd: i64,
        pid: u32,
        title: &str,
        class: &str,
        visible: bool,
        owner: i64,
    ) -> WindowNode {
        WindowNode {
            hwnd,
            pid,
            class_name: class.to_string(),
            title: title.to_string(),
            visible,
            rect: Rect {
                left: 0,
                top: 0,
                right: 800,
                bottom: 600,
            },
            style: 0,
            ex_style: 0,
            owner,
            parent: 0,
            children: Vec::new(),
            has_adfit_child: None,
        }
    }

    const CLASS: &str = "Qt6110QWindowIcon";

    #[test]
    fn hidden_startup_window_is_not_counted() {
        // 로그인 자동 시작 직후: 창은 있지만 숨겨져 있다.
        let mut fake = FakeWin32::default();
        fake.add_window(window(1, 42, MAIN_WINDOW_TITLE, CLASS, false, 0), vec![]);
        use qt6_win32::Win32Backend as _;
        fake.hide_window(1).unwrap();
        assert_eq!(visible_main_window_count(&fake, 42), 0);
    }

    #[test]
    fn minimized_main_window_is_not_counted() {
        // 최소화된 창은 보이는 상태지만 레이아웃이 갱신되지 않는다.
        let mut fake = FakeWin32::default();
        let mut minimized = window(1, 42, MAIN_WINDOW_TITLE, CLASS, true, 0);
        minimized.style = WS_MINIMIZE;
        fake.add_window(minimized, vec![]);
        assert_eq!(visible_main_window_count(&fake, 42), 0);
    }

    #[test]
    fn only_the_targets_visible_unowned_main_window_counts() {
        let mut fake = FakeWin32::default();
        fake.add_window(window(1, 42, MAIN_WINDOW_TITLE, CLASS, true, 0), vec![]);
        // 다른 프로세스·소유 팝업·다른 제목·다른 클래스는 제외한다.
        fake.add_window(window(2, 7, MAIN_WINDOW_TITLE, CLASS, true, 0), vec![]);
        fake.add_window(window(3, 42, MAIN_WINDOW_TITLE, CLASS, true, 1), vec![]);
        fake.add_window(window(4, 42, "KakaoTalkUI", CLASS, true, 0), vec![]);
        fake.add_window(
            window(5, 42, MAIN_WINDOW_TITLE, "Chrome_WidgetWin_1", true, 0),
            vec![],
        );
        assert_eq!(visible_main_window_count(&fake, 42), 1);
    }
}
