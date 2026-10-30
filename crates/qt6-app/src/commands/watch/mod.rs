//! 상주 감시 명령 (SRP: 이벤트 기반 관찰/적용 루프만 담당).
//!
//! DIP: 오케스트레이션(`run_watch`)은 단계(`round`)와 상태(`session`)의
//! 좁은 인터페이스에만 의존한다. 단계별 상세는 각 모듈이 소유한다 (OCP).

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
        // 대기 틱에서 수집된 클릭을 모아 다음 유효 라운드에서 처리한다.
        // 과거에는 유효 라운드가 아닐 때 받은 메뉴가 버려져 클릭이 씹혔다.
        let mut pending = round::MenuFlags::default();
        loop {
            if crate::runtime::WATCH_STOP.load(std::sync::atomic::Ordering::SeqCst)
                || qt6_win32::quit_requested()
                || std::fs::remove_file(session.paths.watch_stop_request()).is_ok()
            {
                break;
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
                break;
            }
            // 이벤트 대기 (디바운스) — 타임아웃이면 주기 재평가로 폴백.
            if !round::wait_for_event(&session) {
                // 메뉴 헤더(툴팁·카운터·시작프로그램 체크)는 쉬는 틱에도
                // 최신으로 둔다. 클릭 이월분은 버리지 않는다.
                round::sync_tooltip(&mut session);
                continue;
            }
            // PID 재확인: 프로세스 재시작 시 타깃을 다시 찾는다.
            if session.refresh_target_on_restart() {
                break;
            }
            // I10: 주기적 드리프트 검사. 불일치 시 observe-only로 고정.
            session.check_drift();
            // 트레이 메뉴: 여섯 보조 명령 배분 (복원·적용 제외).
            round::dispatch_menu(&mut session, &pending, qt6_win32::shell_open);
            // 트레이 메뉴: 수동 복원.
            if pending.restore {
                round::handle_menu_restore(&mut session);
            }
            // 트레이 메뉴: 1회 적용 (명시적 승인 — 검증·게이트는 그대로).
            let plan = round::plan_round(&mut session, pending.apply);
            pending = round::MenuFlags::default();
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
        }

        teardown(session);
    }
}

/// 종료 시 복원 (R07: 소유분만). 죽은 소유자 항목은 먼저 정리한다.
#[cfg(windows)]
fn teardown(mut session: session::WatchSession) {
    use qt6_win32::RealWin32;

    let _ = session.stop_tx.try_send(());
    // 복원 응답을 기다리는 동안에도 트레이가 응답하게 한다.
    let tray = &session.tray;
    let layout_restore_failed = session
        .reflow
        .stop_with(|| {
            if let Some((t, _)) = tray {
                t.pump();
            }
        })
        .is_err();
    let mut backend = RealWin32::new();
    let mut records = match qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE) {
        Some(live) => session
            .engine
            .journal
            .prune_dead_entries(session.pid, &live),
        None => Vec::new(),
    };
    records.extend(
        session
            .engine
            .restore(&mut backend, session.pid, session.start),
    );
    // 재시작 시 정리된 구세대 보고를 합친다 (정보 유실 방지).
    records.extend(session.retired);
    let _ = session.engine.save_journal(&session.paths.journal_file);
    let failed = records
        .iter()
        .filter(|r| r.status == qt6_engine::RestoreStatus::Failed)
        .count();
    if let Some((t, _)) = &session.tray {
        let okc = records
            .iter()
            .filter(|r| r.status == qt6_engine::RestoreStatus::Restored)
            .count();
        t.notify(
            "카카오톡 Qt6 광고 차단기",
            &format!("종료합니다: {okc}개 창 복원"),
        );
    }
    println!(
        "watch: stopped after {} rounds; restored {} window(s); max round {}ms",
        session.rounds,
        records.len(),
        session.max_round_ms,
    );
    // `exit`는 Drop을 건너뛰므로 트레이 아이콘을 먼저 지운다 (유령 아이콘 방지).
    drop(session.tray.take());
    std::process::exit(if failed > 0 || layout_restore_failed {
        5
    } else {
        0
    });
}
