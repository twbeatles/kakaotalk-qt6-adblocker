//! 라운드 단계 회귀 테스트 (SRP: 동작 계약만 검증).
//!
//! `idle_session` 헬퍼로 격리된 세션을 만들고, 메뉴 라우팅·적용 계획·
//! 재시도·업데이트 결과의 계약을 확인한다. 셸·프로세스 부작용은 주입된
//! 스텁(`record_open`, `spawn_ok`/`spawn_fail`)으로 차단한다.

use super::super::session::WatchSession;
use super::*;

pub(crate) fn idle_session() -> WatchSession {
    let (stop_tx, _) = crossbeam_channel::bounded::<()>(1);
    let profile = qt6_core::LayoutProfile::parse_json(include_str!(
        "../../../../../../profiles/beta-26.9.2.447.json"
    ))
    .expect("bundled profile parses");
    // 세션마다 고유 경로: 영속 의도(설정 파일)를 병렬 테스트가 공유하지 않게 한다.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let appdata = std::env::temp_dir().join(format!(
        "qt6adb-round-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    WatchSession {
        pid: 0,
        start: 0,
        apply_mode: false,
        tray_mode: false,
        suspended: false,
        suspend_streak: 0,
        rounds: 0,
        tick_ms: 3_600_000,
        no_reflow: false,
        last_full: std::time::Instant::now(),
        last_drift_check: std::time::Instant::now(),
        last_status: String::new(),
        last_tooltip: String::new(),
        layout_error: None,
        persistence_error: None,
        engine: qt6_engine::Engine::new(),
        retired: Vec::new(),
        confirmed_last: 0,
        hidden_total: 0,
        restore_failures: 0,
        update_check: None,
        update_available: None,
        update_check_auto: false,
        auto_update_checked: false,
        reflow: qt6_app::reflow::ReflowRuntime::default(),
        reflow_retry: qt6_app::reflow::ReflowRetry::default(),
        paths: qt6_app::config::RuntimePaths {
            appdata_dir: appdata.clone(),
            settings_file: appdata.join("s.json"),
            profiles_file: appdata.join("p.json"),
            log_file: appdata.join("l.log"),
            journal_file: appdata.join("j.json"),
        },
        profile,
        hook_events: None,
        next_tray_retry: None,
        stop_tx,
        tray: None,
        unidentified_pid: None,
        update_installer: None,
        last_dropped: 0,
        max_round_ms: 0,
    }
}

#[test]
fn wait_without_hook_yields_cpu() {
    let session = idle_session();
    let start = std::time::Instant::now();
    assert!(!wait_for_event(&session));
    // 바쁜 루프 방지: 최소 대기 하한을 채운다.
    assert!(
        start.elapsed() >= std::time::Duration::from_millis(FALLBACK_IDLE_MS),
        "hook-less wait must sleep"
    );
}

#[test]
fn tray_snapshot_mirrors_session_counters() {
    // 메뉴 헤더·상태 풍선의 재료가 세션 값을 그대로 반영한다.
    let mut session = idle_session();
    session.apply_mode = true;
    session.rounds = 12;
    session.confirmed_last = 1;
    session.hidden_total = 3;
    session.restore_failures = 2;
    session.last_status = "차단 중".to_string();
    let snapshot = tray_snapshot(&session);
    assert!(snapshot.enabled);
    assert_eq!(snapshot.rounds, 12);
    assert_eq!(snapshot.confirmed_ads, 1);
    assert_eq!(snapshot.hidden_total, 3);
    assert_eq!(snapshot.restore_failures, 2);
    assert_eq!(snapshot.last_status, "차단 중");
    assert!(snapshot.hook_degraded, "테스트 세션에는 후크가 없다");
}

#[test]
fn menu_reset_failures_clears_counter_and_reports() {
    let mut session = idle_session();
    session.restore_failures = 3;
    handle_menu_reset_failures(&mut session);
    assert_eq!(session.restore_failures, 0);
    assert_eq!(session.last_status, "복원 실패 기록을 지웠습니다");
}

#[test]
fn menu_toggle_off_stops_blocking_but_keeps_observing() {
    let mut session = idle_session();
    session.pid = 42;
    session.apply_mode = true;
    handle_menu_toggle_enabled(&mut session);
    assert!(!session.apply_mode);
    assert_eq!(session.last_status, "차단 중지 · 관찰 유지");
}

#[test]
fn disabling_legacy_blocking_restores_only_the_window_owned_by_this_session() {
    use qt6_win32::{FakeWin32, Win32Backend};
    const TARGET: u32 = 42;
    const START: u64 = 100;
    const OWNED: i64 = 12;
    const OTHER: i64 = 13;
    let mut session = idle_session();
    session.pid = TARGET;
    session.start = START;
    session.no_reflow = true;
    session.apply_mode = true;
    let mut backend = FakeWin32::new();
    for hwnd in [OWNED, OTHER] {
        backend.add_window(
            qt6_core::WindowNode {
                hwnd,
                pid: TARGET,
                class_name: "Fixture".to_string(),
                title: String::new(),
                visible: true,
                rect: qt6_core::Rect {
                    left: 0,
                    top: 0,
                    right: 100,
                    bottom: 100,
                },
                style: 0,
                ex_style: 0,
                owner: 0,
                parent: 0,
                children: vec![],
                has_adfit_child: None,
            },
            vec![],
        );
        backend.hide_window(hwnd).unwrap();
    }
    let stamp = backend.stamp_window(OWNED).unwrap();
    session
        .engine
        .journal
        .record_hide(OWNED, TARGET, START, "Fixture", true, 1);
    session
        .engine
        .journal
        .bind_identity(OWNED, TARGET, START, stamp, 0);
    super::menu::handle_menu_toggle_enabled_with(&mut session, &mut backend);
    assert_eq!(backend.show_calls, 1);
    assert!(!backend.is_hidden(OWNED));
    assert!(backend.is_hidden(OTHER));
    assert!(!persisted_intent(&session));
    assert!(session.last_status.contains("1개"));
}

#[test]
fn manual_restore_reports_failed_journal_save_without_a_success_message() {
    let mut session = idle_session();
    std::fs::create_dir_all(&session.paths.journal_file).unwrap();
    handle_menu_restore(&mut session);
    assert!(!session.apply_mode);
    assert!(
        session
            .last_status
            .contains("복원 기록을 저장하지 못했습니다")
    );
}

#[test]
fn manual_restore_does_not_confirm_a_layout_left_by_an_untracked_helper() {
    let mut session = idle_session();
    let controls = session.paths.appdata_dir.join("reflow-runtime");
    std::fs::create_dir_all(&controls).unwrap();
    std::fs::write(
        controls.join("qt-reflow-state.json"),
        r#"{"session_id":"fixture","status":"APPLIED_EXPERIMENT"}"#,
    )
    .unwrap();
    handle_menu_restore(&mut session);
    assert!(session.last_status.contains("복원을 확인하지 못했습니다"));
}

#[test]
fn drift_check_suspends_unverified_build() {
    // I10: 검증 실패 1회로 즉시 중단한다. pid 0은 절대 검증되지 않는다.
    let mut session = idle_session();
    session.pid = 0;
    session.start = 0;
    // 30초 검사 주기를 확실히 넘기되 갓 부팅한 기기에서도 패닉이 없다.
    // (빌드 후 테스트가 돌 때는 업타임이 항상 이를 넘는다.)
    session.last_drift_check = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(31))
        .unwrap_or_else(std::time::Instant::now);
    session.check_drift();
    assert!(session.suspended);
    assert_eq!(session.suspend_streak, 0);
}

#[test]
fn drift_check_is_throttled_within_window() {
    // 30초 검사 주기 안에서는 판정을 건드리지 않는다.
    let mut session = idle_session();
    session.pid = 0;
    session.suspended = false;
    session.suspend_streak = 7;
    session.check_drift();
    assert!(!session.suspended);
    assert_eq!(session.suspend_streak, 7);
}

static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn record_open(target: &str) -> bool {
    OPENED.lock().unwrap().push(target.to_string());
    // 실패로 돌려 셸 팝업 없이 라우팅·상태까지 검증한다.
    false
}

#[test]
fn idle_tick_clicks_carry_into_next_round() {
    // 대기 틱에서 모은 클릭은 버리지 않고 다음 유효 라운드로 이월한다.
    let mut pending = MenuFlags::default();
    assert!(pending.is_empty());
    pending.absorb(MenuFlags {
        apply: true,
        ..Default::default()
    });
    pending.absorb(MenuFlags {
        restore: true,
        check_update: true,
        ..Default::default()
    });
    assert!(!pending.is_empty());
    assert!(pending.apply);
    assert!(pending.restore);
    assert!(pending.check_update);
    assert!(!pending.open_logs);
}

#[test]
fn dispatch_menu_routes_open_and_reset_flags() {
    let mut session = idle_session();
    session.apply_mode = true;
    session.restore_failures = 3;
    OPENED.lock().unwrap().clear();

    let menu = MenuFlags {
        toggle_enabled: true,
        reset_failures: true,
        open_logs: true,
        ..MenuFlags::default()
    };
    dispatch_menu(&mut session, &menu, record_open);

    assert!(!session.apply_mode);
    assert_eq!(session.restore_failures, 0);
    {
        let opened = OPENED.lock().unwrap();
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0], session.paths.appdata_dir.to_string_lossy());
    }
    assert_eq!(session.last_status, "로그 폴더 열기 실패");

    OPENED.lock().unwrap().clear();
    let menu = MenuFlags {
        open_releases: true,
        ..MenuFlags::default()
    };
    dispatch_menu(&mut session, &menu, record_open);
    {
        let opened = OPENED.lock().unwrap();
        assert_eq!(opened.as_slice(), [RELEASES_URL]);
    }
    assert_eq!(session.last_status, "릴리스 페이지 열기 실패");
}

fn persisted_intent(session: &WatchSession) -> bool {
    qt6_app::settings::AppSettings::load(&session.paths.settings_file)
        .unwrap()
        .blocking_enabled
}

#[test]
fn reflow_failure_keeps_user_intent() {
    let mut session = idle_session();
    set_blocking_intent(&mut session, true);
    let now = std::time::Instant::now();
    record_reflow_failure(&mut session, "레이아웃 실행기가 종료됨: 0", now);
    // 실패는 의도를 끄지 않는다: 재부팅도 계속 차단 모드로 시작한다.
    assert!(session.apply_mode);
    assert!(persisted_intent(&session));
    assert!(session.layout_error.is_some());
    // 백오프 동안은 재시도하지 않고, 간격이 지나면 다시 시도한다.
    assert!(!session.reflow_retry.due(now));
    assert!(
        session
            .reflow_retry
            .due(now + qt6_app::reflow::RETRY_DELAYS[0])
    );
}

#[test]
fn toggling_blocking_persists_the_intent_for_next_launch() {
    // ISSUE-001: 등록 뒤의 [차단 끄기/켜기]가 재부팅·재실행에 반영된다.
    let mut session = idle_session();
    set_blocking_intent(&mut session, true);
    handle_menu_toggle_enabled(&mut session);
    assert!(!session.apply_mode);
    assert!(!persisted_intent(&session), "끈 의도가 저장돼야 한다");
    enable_blocking_verified(&mut session);
    assert!(session.apply_mode);
    assert!(persisted_intent(&session), "켠 의도가 저장돼야 한다");
}

#[test]
fn menu_restore_persists_blocking_off() {
    let mut session = idle_session();
    set_blocking_intent(&mut session, true);
    handle_menu_restore(&mut session);
    assert!(!session.apply_mode);
    assert!(!persisted_intent(&session));
}

#[test]
fn enabling_after_verification_clears_stale_suspension() {
    // G5: 검증을 통과해 켰으면 이전 드리프트 보류로 적용이 멈추지 않는다.
    let mut session = idle_session();
    session.pid = 42;
    session.suspended = true;
    session.suspend_streak = 2;
    enable_blocking_verified(&mut session);
    assert!(!session.suspended);
    assert_eq!(session.suspend_streak, 0);
    assert!(plan_round(&mut session, false).do_apply);
}

#[test]
fn verification_failure_cancels_the_current_round() {
    let mut session = idle_session();
    session.pid = 42;
    session.apply_mode = true;
    let plan = plan_round_with(&mut session, true, |_, _| false);
    assert!(session.suspended);
    assert!(!plan.do_apply);
    assert!(!plan.menu_round);
    assert!(run_legacy_apply_step(&mut session, false));
    assert!(session.engine.journal.is_empty());
}

#[test]
fn explicit_apply_rechecks_a_suspended_target_before_releasing_the_circuit() {
    let mut session = idle_session();
    session.pid = 42;
    session.apply_mode = true;
    session.suspended = true;
    session.engine.respawn_circuit_open = true;
    let refused = plan_round_with(&mut session, true, |_, _| false);
    assert!(!refused.do_apply);
    assert!(session.engine.respawn_circuit_open);
    let verified = plan_round_with(&mut session, true, |_, _| true);
    assert!(verified.do_apply && verified.menu_round);
    assert!(!session.suspended);
    assert!(!session.engine.respawn_circuit_open);
}

#[test]
fn absent_target_never_has_an_apply_plan() {
    let mut session = idle_session();
    session.apply_mode = true;
    assert!(!plan_round_with(&mut session, false, |_, _| true).do_apply);
}

#[test]
fn blocking_intent_can_be_changed_while_waiting() {
    let mut session = idle_session();
    handle_menu_toggle_enabled(&mut session);
    assert!(session.apply_mode);
    assert!(persisted_intent(&session));
    assert!(!plan_round(&mut session, false).do_apply);
    handle_menu_toggle_enabled(&mut session);
    assert!(!session.apply_mode);
    assert!(!persisted_intent(&session));
}

#[test]
fn repeated_toggles_and_restore_apply_order_are_preserved() {
    use qt6_win32::TrayCommand::*;
    let mut session = idle_session();
    process_menu(
        &mut session,
        MenuFlags {
            ordered: vec![ToggleEnabled, ToggleEnabled],
            ..Default::default()
        },
        |_| true,
    );
    assert!(!session.apply_mode);
    process_menu(
        &mut session,
        MenuFlags {
            ordered: vec![ApplyOnce, RestoreNow],
            ..Default::default()
        },
        |_| true,
    );
    assert!(!session.apply_mode);
    process_menu(
        &mut session,
        MenuFlags {
            ordered: vec![RestoreNow, ApplyOnce],
            ..Default::default()
        },
        |_| true,
    );
    assert!(session.apply_mode);
    assert!(persisted_intent(&session));
    assert!(session.engine.journal.is_empty());
}

#[test]
fn failed_intent_save_is_visible_without_losing_the_session_choice() {
    let mut session = idle_session();
    std::fs::create_dir_all(&session.paths.settings_file).unwrap();
    set_blocking_intent(&mut session, false);
    assert!(!session.apply_mode);
    // 저장 실패는 트레이 "확인 필요"로 남는다 (툴팁·메뉴·상태 풍선).
    let snapshot = tray_snapshot(&session);
    assert!(
        snapshot
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("설정 저장 실패"))
    );
    assert!(qt6_win32::tray_tooltip(&snapshot).contains("확인 필요"));
}

#[test]
fn layout_mode_snapshot_reports_layout_state() {
    // ISSUE-003: 기본 경로는 창 카운터가 아니라 레이아웃 정리 상태를 보인다.
    let mut session = idle_session();
    session.apply_mode = true;
    session.pid = 42; // 대기(pid 0)가 아니라 대상이 있는 상태
    let snapshot = tray_snapshot(&session);
    assert!(snapshot.layout_mode);
    assert!(!snapshot.layout_active, "헬퍼가 없으면 정리 대기");
    assert!(qt6_win32::tray_tooltip(&snapshot).contains("광고 영역 정리 대기"));
    session.no_reflow = true;
    assert!(!tray_snapshot(&session).layout_mode);
}

/// 바로 끝난 설치 프로세스.
fn spawn_ok() -> std::io::Result<UpdateInstaller> {
    Ok(Box::new(|| false))
}

fn spawn_fail() -> std::io::Result<UpdateInstaller> {
    Err(std::io::Error::other("denied"))
}

#[test]
fn install_update_requires_a_found_version() {
    let mut session = idle_session();
    handle_menu_install_update_with(&mut session, spawn_ok);
    assert!(
        session.last_status.contains("업데이트 확인"),
        "{}",
        session.last_status
    );
    session.update_available = Some("9.9.9".into());
    handle_menu_install_update_with(&mut session, spawn_ok);
    assert!(
        session.last_status.contains("v9.9.9 설치를 시작"),
        "{}",
        session.last_status
    );
    handle_menu_install_update_with(&mut session, spawn_fail);
    assert!(
        session.last_status.contains("시작 실패"),
        "{}",
        session.last_status
    );
}

/// 입력 조건: 첫 설치가 실행 중일 때 다시 누른다. 기대 결과: 실행은 1회이고,
/// 끝난 뒤에는 다시 실행할 수 있다 (ISSUE-040).
#[test]
fn install_update_runs_one_installer_at_a_time() {
    use std::{cell::Cell, rc::Rc};
    let mut session = idle_session();
    session.update_available = Some("9.9.9".into());
    let running = Rc::new(Cell::new(true));
    let spawned = Rc::new(Cell::new(0));
    let press = |session: &mut WatchSession| {
        let (running, spawned) = (running.clone(), spawned.clone());
        handle_menu_install_update_with(session, move || {
            spawned.set(spawned.get() + 1);
            Ok(Box::new(move || running.get()))
        });
    };
    press(&mut session);
    press(&mut session);
    assert_eq!(spawned.get(), 1);
    assert!(
        session.last_status.contains("이미 업데이트를 설치"),
        "{}",
        session.last_status
    );
    running.set(false);
    press(&mut session);
    assert_eq!(spawned.get(), 2);
    assert!(session.last_status.contains("설치를 시작"));
}

#[test]
fn update_check_that_ends_without_a_result_can_be_retried() {
    let mut session = idle_session();
    let (tx, rx) = crossbeam_channel::bounded::<UpdateCheckResult>(1);
    session.update_check = Some(rx);
    session.update_available = Some("1.0.0".into());
    poll_update_result(&mut session);
    assert!(session.update_check.is_some(), "아직 확인 중");
    drop(tx);
    poll_update_result(&mut session);
    assert!(session.update_check.is_none());
    assert_eq!(session.update_available.as_deref(), Some("1.0.0"));
}

#[test]
fn update_result_keeps_found_version_on_transient_failure() {
    let mut session = idle_session();
    let send = |session: &mut WatchSession, result: UpdateCheckResult| {
        let (tx, rx) = crossbeam_channel::bounded(1);
        tx.send(result).unwrap();
        session.update_check = Some(rx);
        poll_update_result(session);
    };
    send(
        &mut session,
        UpdateCheckResult {
            message: "new".into(),
            available: Some("1.0.0".into()),
            up_to_date: false,
        },
    );
    assert_eq!(session.update_available.as_deref(), Some("1.0.0"));
    // 일시 네트워크 오류는 찾아 둔 새 버전을 지우지 않는다.
    send(
        &mut session,
        UpdateCheckResult {
            message: "fail".into(),
            available: None,
            up_to_date: false,
        },
    );
    assert_eq!(session.update_available.as_deref(), Some("1.0.0"));
    // 최신 확인은 지운다.
    send(
        &mut session,
        UpdateCheckResult {
            message: "latest".into(),
            available: None,
            up_to_date: true,
        },
    );
    assert!(session.update_available.is_none());
}

#[test]
fn retry_limit_halts_until_explicit_reapply() {
    let mut session = idle_session();
    session.apply_mode = true;
    let now = std::time::Instant::now();
    for _ in 0..=qt6_app::reflow::RETRY_DELAYS.len() {
        record_reflow_failure(&mut session, "x", now);
    }
    assert!(session.reflow_retry.halted());
    assert!(session.apply_mode, "halting never flips the user's intent");
    assert!(
        session
            .layout_error
            .as_deref()
            .is_some_and(|e| e.contains("재시도 한도"))
    );
}

#[test]
fn dropped_delta_is_monotonic() {
    let mut session = idle_session();
    let first = dropped_delta(&mut session);
    let second = dropped_delta(&mut session);
    assert_eq!(second, 0, "no hook traffic in test");
    assert_eq!(first, second);
}

#[test]
fn snapshot_reports_waiting_version_and_no_notice_when_idle() {
    let session = idle_session();
    let snapshot = tray_snapshot(&session);
    assert!(snapshot.waiting, "pid 0은 카카오톡 대기");
    assert_eq!(snapshot.version, qt6_app::config::VERSION);
    assert_eq!(snapshot.notice, None);
}

#[test]
fn first_transient_layout_failure_is_not_raised_as_notice() {
    // 첫 실패는 몇 초 뒤 재시도로 성공하는 일이 잦다: 풍선과 같은 기준으로
    // "확인 필요"를 미룬다. 연속 실패가 기준에 이르면 올린다.
    let mut session = idle_session();
    session.pid = 42;
    session.apply_mode = true;
    let now = std::time::Instant::now();
    session.reflow_retry.on_failure(now);
    session.layout_error = Some("레이아웃 정리 중단: x".to_string());
    assert_eq!(tray_notice(&session), None);
    while session.reflow_retry.failures() < reflow_step::FAILURE_BALLOON_AT {
        session.reflow_retry.on_failure(now);
    }
    assert_eq!(
        tray_notice(&session).as_deref(),
        Some("레이아웃 정리 중단: x")
    );
}

#[test]
fn restore_error_without_retry_history_is_a_notice() {
    // 복원 미확인(정지 실패)은 재시도 실패가 아니므로 바로 알린다.
    let mut session = idle_session();
    session.layout_error = Some("복원 미확인".to_string());
    assert_eq!(tray_notice(&session).as_deref(), Some("복원 미확인"));
}

#[test]
fn suspended_target_raises_unverified_notice_with_next_step() {
    let mut session = idle_session();
    session.pid = 42;
    session.apply_mode = true;
    session.suspended = true;
    let notice = tray_notice(&session).unwrap();
    assert!(notice.contains("[업데이트 확인]"), "{notice}");
    // 대기(pid 0)의 suspended는 문제가 아니다.
    session.pid = 0;
    assert_eq!(tray_notice(&session), None);
}

#[test]
fn stale_restore_status_is_raised_as_notice() {
    let mut session = idle_session();
    session.last_status = reflow_step::STALE_RESTORE_STATUS.to_string();
    assert_eq!(
        tray_notice(&session).as_deref(),
        Some(reflow_step::STALE_RESTORE_STATUS)
    );
}

#[test]
fn unverified_build_auto_checks_for_updates_once_per_tray_session() {
    let mut session = idle_session();
    let mut started = 0;
    // 콘솔 실행은 사용자 요청 없는 네트워크 접속을 하지 않는다.
    assert!(!update_round::auto_check_update_with(&mut session, |_| {
        started += 1
    }));
    session.tray_mode = true;
    assert!(update_round::auto_check_update_with(&mut session, |_| {
        started += 1
    }));
    assert!(!update_round::auto_check_update_with(&mut session, |_| {
        started += 1
    }));
    assert_eq!(started, 1);
    // 이미 새 버전을 알고 있으면 다시 확인하지 않는다.
    let mut known = idle_session();
    known.tray_mode = true;
    known.update_available = Some("9.9.9".into());
    assert!(!update_round::auto_check_update_with(&mut known, |_| {}));
}

#[test]
fn automatic_check_is_silent_unless_a_new_version_exists() {
    let mut session = idle_session();
    let send = |session: &mut WatchSession, available: Option<&str>| {
        let (tx, rx) = crossbeam_channel::bounded(1);
        tx.send(UpdateCheckResult {
            message: "m".into(),
            available: available.map(str::to_string),
            up_to_date: available.is_none(),
        })
        .unwrap();
        session.update_check = Some(rx);
        session.update_check_auto = true;
        poll_update_result(session);
    };
    send(&mut session, None);
    assert!(!session.update_check_auto, "자동 표식은 결과마다 지운다");
    assert!(session.update_available.is_none());
    send(&mut session, Some("2.0.0"));
    assert_eq!(session.update_available.as_deref(), Some("2.0.0"));
}
