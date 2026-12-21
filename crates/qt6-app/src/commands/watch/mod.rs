//! 상주 감시 명령 (SRP: 이벤트 기반 관찰/적용 루프만 담당).
//!
//! DIP: 오케스트레이션(`run_watch`)은 단계(`round`)와 상태(`session`)의
//! 좁은 인터페이스에만 의존한다. 단계별 상세는 각 모듈이 소유한다 (OCP).

pub mod purge;
pub mod round;
pub mod session;

use qt6_core::LayoutProfile;

use crate::cli::Cli;

/// 상주 모드: WinEventHook 이벤트 + 주기 재평가 + 드리프트 중단.
pub fn run_watch(profile: &LayoutProfile, cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = (profile, cli);
        eprintln!("error: watch requires Windows (Win32)");
        crate::runtime::exit_code_for(2);
    }
    #[cfg(windows)]
    {
        let mut session = session::WatchSession::begin(profile, cli);
        // 시작부터 미검증 빌드면 새 차단기가 있는지 1회 확인한다 (설치는 사용자 선택).
        if session.suspended && session.pid != 0 {
            round::auto_check_update_for_unverified(&mut session);
        }
        // The event loop is ready even if KakaoTalk is not running yet.
        if qt6_updater::signal_update_readiness_if_requested() {
            qt6_app::log::log_event(
                &session.paths.log_file,
                "update: watch loop ready; target layout is reported separately",
            );
        }
        // 대기 틱에서 수집된 클릭을 모아 다음 유효 라운드에서 처리한다.
        // 과거에는 유효 라운드가 아닐 때 받은 메뉴가 버려져 클릭이 씹혔다.
        let mut pending = round::MenuFlags::default();
        let stop_request = loop {
            let request =
                qt6_app::exit_report::take_stop_request(&session.paths.watch_stop_request());
            if crate::runtime::WATCH_STOP.load(std::sync::atomic::Ordering::SeqCst)
                || qt6_win32::quit_requested()
                || request.is_some()
            {
                break request;
            }
            // 라운드 소요 관측 (동작 변경 없음, 진단용 최대값만 기록).
            let round_start = std::time::Instant::now();
            // 트레이 메시지 펌프 + 메뉴 명령 수신.
            pending.absorb(round::pump_tray(&session));
            // 로그인 직후 설치 실패분: 셸이 준비되면 아이콘을 뒤늦게 등록한다.
            session.retry_tray_install_if_due();
            round::poll_update_result(&mut session);
            // 종료 요청은 다음 이벤트를 기다리지 않고 즉시 반영한다.
            if crate::runtime::WATCH_STOP.load(std::sync::atomic::Ordering::SeqCst)
                || qt6_win32::quit_requested()
            {
                break qt6_app::exit_report::take_stop_request(&session.paths.watch_stop_request());
            }
            // 이벤트 대기 (디바운스) — 타임아웃이면 주기 재평가로 폴백.
            if pending.is_empty() && !round::wait_for_event(&session) {
                // 메뉴 헤더(툴팁·카운터·시작프로그램 체크)는 쉬는 틱에도
                // 최신으로 둔다. 클릭 이월분은 버리지 않는다.
                round::sync_tooltip(&mut session);
                continue;
            }
            // PID 재확인: 프로세스 재시작 시 타깃을 다시 찾는다.
            if session.refresh_target_on_restart() {
                break qt6_app::exit_report::take_stop_request(&session.paths.watch_stop_request());
            }
            // I10: 주기적 드리프트 검사. 불일치 시 observe-only로 고정.
            session.check_drift();
            let plan = round::process_menu(
                &mut session,
                std::mem::take(&mut pending),
                qt6_win32::shell_open,
            );
            if session.pid == 0 {
                session.last_status = session::WAITING_STATUS.to_string();
                session.last_full = std::time::Instant::now();
                round::sync_tooltip(&mut session);
                continue;
            }
            session.rounds += 1;
            session.last_full = std::time::Instant::now();
            if plan.do_apply && !session.no_reflow {
                // 실패 뒤 백오프 대기 중이면 이번 라운드는 관찰만 한다.
                if plan.menu_round || session.reflow_retry.due(std::time::Instant::now()) {
                    round::run_reflow_step(&mut session, plan.menu_round);
                } else {
                    round::run_shadow_step(&mut session);
                }
            } else if plan.do_apply {
                if round::run_legacy_apply_step(&mut session, plan.menu_round) {
                    continue;
                }
            } else {
                round::run_shadow_step(&mut session);
            }
            round::sync_tooltip(&mut session);
            session.max_round_ms = session.max_round_ms.max(round_start.elapsed().as_millis());
        };

        teardown(session, stop_request.as_deref());
    }
}

/// 종료 시 복원 (R07: 소유분만). 죽은 소유자 항목은 먼저 정리한다.
///
/// 순서 보장: 강제 종료(콘솔 닫기·로그오프·OS 종료)로 프로세스가 곧 죽을 수
/// 있으므로, 미확인 결과를 먼저 기록하고 레거시 저널 복원·저장을 수행한다.
/// 리플로우 응답을 확인한 뒤 최종 결과를 기록한다.
#[cfg(windows)]
fn teardown(mut session: session::WatchSession, stop_request: Option<&str>) {
    use qt6_win32::RealWin32;

    let _ = session.stop_tx.try_send(());
    let exit_result = session.paths.watch_exit_result();
    let pending = qt6_app::exit_report::ExitSummary {
        restored_ok: false,
        message: "종료 중: 복원 결과를 아직 확인하지 못했습니다".into(),
    };
    if let Err(error) =
        qt6_app::exit_report::write_exit_result(&exit_result, &pending, stop_request)
    {
        qt6_app::log::log_event(
            &session.paths.log_file,
            &format!("exit result write failed: {error}"),
        );
    }
    // 1. 레거시 저널을 먼저 복원하고 저장한다.
    let mut backend = RealWin32::new();
    let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
    let mut records = session
        .engine
        .prepare_generation(session.pid, session.start, live.as_ref());
    records.extend(
        session
            .engine
            .restore(&mut backend, session.pid, session.start),
    );
    // 재시작 시 정리된 구세대 보고를 합친다 (정보 유실 방지).
    records.append(&mut session.retired);
    let journal_saved = round::persist_journal(&mut session);
    // 2. 리플로우 헬퍼 복원 (트레이 펌프 병행, 강제 종료 시 단축 대기).
    // 복원 응답을 기다리는 동안에도 트레이가 응답하게 한다.
    let tray = &session.tray;
    let layout_active = session.reflow.is_holding();
    let stop_result = session.reflow.stop_with_budget(
        crate::runtime::remaining_teardown_wait(),
        || {
            if let Some((t, _)) = tray {
                t.pump();
            }
        },
        crate::runtime::remaining_teardown_wait,
    );
    if qt6_app::reflow::detect_unclean_shutdown(&session.paths.appdata_dir).is_some() {
        let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
        qt6_app::reflow::prune_superseded_stale_state(&session.paths.appdata_dir, live.as_ref());
    }
    let layout_error =
        qt6_app::reflow::confirm_restore(&session.paths.appdata_dir, stop_result).err();
    let layout_restore_failed = layout_error.is_some();
    let failed = records
        .iter()
        .filter(|r| r.status == qt6_engine::RestoreStatus::Failed)
        .count();
    let restored = records
        .iter()
        .filter(|r| r.status == qt6_engine::RestoreStatus::Restored)
        .count();
    // 트레이 상주는 종료 코드를 아무도 보지 못한다: 복원 결과를 알림·로그·
    // 결과 파일(`--stop`·`--update`가 읽는다)에 같은 판정으로 남긴다.
    let summary = qt6_app::exit_report::summarize_exit(
        layout_active,
        layout_error.as_deref(),
        restored,
        failed,
        journal_saved,
    );
    qt6_app::log::log_event(
        &session.paths.log_file,
        &format!(
            "watch exit: restored_ok={} layout_active={layout_active} windows_restored={restored} windows_failed={failed} journal_saved={journal_saved}{}",
            summary.restored_ok,
            layout_error
                .as_deref()
                .map(|e| format!(" layout_error={e}"))
                .unwrap_or_default()
        ),
    );
    if let Err(error) =
        qt6_app::exit_report::write_exit_result(&exit_result, &summary, stop_request)
    {
        qt6_app::log::log_event(
            &session.paths.log_file,
            &format!("exit result write failed: {error}"),
        );
    }
    // 트레이 "기록 지우고 종료": 복원이 확인된 경우에만 흔적을 지운다.
    // 이 뒤로는 앱 로그를 쓰지 않는다 (지운 폴더를 다시 만들지 않게).
    let (message, warn) = if qt6_win32::purge_requested() {
        let (purged, purge_warn) = purge::finish_purge(&session.paths, summary.restored_ok);
        (
            format!("{}\n{purged}", summary.message),
            purge_warn || !summary.restored_ok,
        )
    } else {
        (summary.message.clone(), !summary.restored_ok)
    };
    if let Some((t, _)) = &session.tray {
        let level = if warn {
            qt6_win32::NotifyLevel::Warning
        } else {
            qt6_win32::NotifyLevel::Info
        };
        t.notify_with(level, "카카오톡 Qt6 광고 차단기", &message);
    }
    if !summary.restored_ok {
        eprintln!("watch: {}", summary.message);
    }
    println!(
        "watch: stopped after {} rounds; restored {} window(s); max round {}ms",
        session.rounds,
        records.len(),
        session.max_round_ms,
    );
    // `exit`는 Drop을 건너뛰므로 트레이 아이콘을 먼저 지운다 (유령 아이콘 방지).
    drop(session.tray.take());
    std::process::exit(if failed > 0 || layout_restore_failed || !journal_saved {
        5
    } else {
        0
    });
}
