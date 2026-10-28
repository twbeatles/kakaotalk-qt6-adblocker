//! 라운드 단계 (SRP: 한 틱의 입력·판정·적용을 작은 단위로 나눈다).
//!
//! ISP: 각 함수는 세션의 좁은 부분만 만진다. 호출 순서(오케스트레이션)는
//! `super::run_watch`가 소유한다.

#![allow(dead_code)]

use super::session::WatchSession;

/// 트레이 메뉴 펌프 결과.
#[derive(Default)]
pub struct MenuFlags {
    pub apply: bool,
    pub restore: bool,
    pub toggle_startup: bool,
    pub toggle_enabled: bool,
    pub reset_failures: bool,
    pub open_logs: bool,
    pub open_releases: bool,
    pub check_update: bool,
}

/// GitHub 릴리스 페이지 (트레이 "릴리스 열기"용).
#[cfg(windows)]
pub const RELEASES_URL: &str = "https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases";

/// 트레이 메시지 펌프 + 메뉴 명령 수신.
#[cfg(windows)]
pub fn pump_tray(session: &WatchSession) -> MenuFlags {
    let mut flags = MenuFlags::default();
    if let Some((t, rx)) = &session.tray {
        t.pump();
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                qt6_win32::TrayCommand::ApplyOnce => flags.apply = true,
                qt6_win32::TrayCommand::RestoreNow => flags.restore = true,
                qt6_win32::TrayCommand::ToggleStartup => flags.toggle_startup = true,
                qt6_win32::TrayCommand::ToggleEnabled => flags.toggle_enabled = true,
                qt6_win32::TrayCommand::ResetRestoreFailures => flags.reset_failures = true,
                qt6_win32::TrayCommand::OpenLogs => flags.open_logs = true,
                qt6_win32::TrayCommand::OpenReleases => flags.open_releases = true,
                qt6_win32::TrayCommand::CheckUpdate => flags.check_update = true,
                qt6_win32::TrayCommand::ShowStatus => {
                    t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
                }
                qt6_win32::TrayCommand::Quit => {
                    crate::runtime::WATCH_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
        }
    }
    flags
}

/// 후크 폴백 시 틱 사이 대기 하한. 후크가 없으면 블로킹 수단이 없으므로
/// 다음 주기까지 바쁘게 돌지 않게 한다 (PERF-001).
#[cfg(windows)]
pub const FALLBACK_IDLE_MS: u64 = 50;

/// 이벤트 대기 (디바운스): 후크 이벤트 또는 주기 재평가 시점이면 true.
#[cfg(windows)]
pub fn wait_for_event(session: &WatchSession) -> bool {
    // 몰려든 이벤트를 비우고 최신 힌트만 남긴다.
    let got_event = session
        .hook_events
        .as_ref()
        .map(|rx| {
            let mut any = false;
            while rx.try_recv().is_ok() {
                any = true;
            }
            any
        })
        .unwrap_or(false)
        || session.hook_events.as_ref().is_some_and(|rx| {
            rx.recv_timeout(std::time::Duration::from_millis(200))
                .is_ok()
        });
    let due_full = session.last_full.elapsed().as_millis() as u64 >= session.tick_ms;
    if !got_event && !due_full {
        // 후크 없음 + 미도래: 블로킹 없이 즉시 복귀하면 바쁜 루프가 되므로
        // 최소 대기로 CPU를 양보한다.
        if session.hook_events.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(FALLBACK_IDLE_MS));
        }
        return false;
    }
    // 디바운스: 몰려든 이벤트를 한 번의 스냅샷으로 합친다.
    std::thread::sleep(std::time::Duration::from_millis(
        qt6_engine::DEBOUNCE_MS.min(session.tick_ms),
    ));
    true
}

/// 트레이 메뉴: 수동 복원.
#[cfg(windows)]
pub fn handle_menu_restore(session: &mut WatchSession) {
    use qt6_win32::RealWin32;

    session.apply_mode = false;
    session.layout_error = session.reflow.stop().err();
    let mut backend = RealWin32::new();
    let recs = session
        .engine
        .restore(&mut backend, session.pid, session.start);
    let _ = session.engine.save_journal(&session.paths.journal_file);
    let okc = recs
        .iter()
        .filter(|r| r.status == qt6_engine::RestoreStatus::Restored)
        .count();
    session.restore_failures = session.restore_failures.saturating_add(
        recs.iter()
            .filter(|r| r.status == qt6_engine::RestoreStatus::Failed)
            .count() as u32,
    );
    session.last_status = session
        .layout_error
        .clone()
        .unwrap_or_else(|| format!("차단 중지 · 레이아웃 및 {okc}개 창 복원"));
    if let Some((t, _)) = &session.tray {
        t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 한 라운드의 적용 계획.
#[cfg(windows)]
pub struct RoundPlan {
    pub do_apply: bool,
    pub menu_round: bool,
}

/// 트레이 메뉴 1회 적용(명시적 승인 — 검증·게이트는 그대로)을 반영해
/// 이번 라운드의 적용 여부를 결정한다.
#[cfg(windows)]
pub fn plan_round(session: &mut WatchSession, menu_apply: bool) -> RoundPlan {
    let mut do_apply = session.apply_mode && !session.suspended;
    let mut menu_round = false;
    if menu_apply {
        if session.suspended {
            session.last_status = "검증 대기 중: 적용 보류".to_string();
            if let Some((t, _)) = &session.tray {
                t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
            }
        } else if !crate::runtime::verify_current_build(&session.profile, session.pid) {
            session.last_status = "빌드 검증 실패: 적용 보류".to_string();
            if let Some((t, _)) = &session.tray {
                t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
            }
            session.suspended = true;
            session.suspend_streak = 0;
        } else {
            session.apply_mode = true;
            session.layout_error = None;
            do_apply = true;
            menu_round = true;
        }
    }
    RoundPlan {
        do_apply,
        menu_round,
    }
}

/// 레이아웃 리플로우 경로 (기본 적용 경로).
#[cfg(windows)]
pub fn run_reflow_step(session: &mut WatchSession, menu_round: bool) {
    let conflicts = qt6_win32::find_conflicting_mutators(std::process::id());
    let result = if conflicts.is_empty() {
        session
            .reflow
            .ensure_running(session.pid, session.start, &session.paths.appdata_dir)
    } else {
        Err("다른 광고 차단기가 실행 중이므로 레이아웃 변경 중지".to_string())
    };
    match result {
        Ok(()) => session.last_status = "하단 광고 영역 제거 · 채팅 목록 확장 중".to_string(),
        Err(error) => {
            let _ = session.reflow.stop();
            session.apply_mode = false;
            session.last_status = format!("레이아웃 정리 중단: {error}");
            session.layout_error = Some(session.last_status.clone());
            qt6_app::log::log_event(&session.paths.log_file, &session.last_status);
            if let Some((t, _)) = &session.tray {
                t.notify("레이아웃 정리 실패", &session.last_status);
            }
        }
    }
    if menu_round {
        if let Some((t, _)) = &session.tray {
            t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
        }
    }
}

/// 레거시 외부 은닉 경로 (`--no-reflow`).
///
/// 반환 `true`면 리스폰 회로가 열려 이번 라운드를 건너뛰어야 한다
/// (원본의 `continue`와 동일 — 툴팁 동기화도 건너뛴다).
#[cfg(windows)]
pub fn run_legacy_apply_step(session: &mut WatchSession, menu_round: bool) -> bool {
    use qt6_win32::RealWin32;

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
        let _ = session.engine.save_journal(&session.paths.journal_file);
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
        let _ = session.engine.save_journal(&session.paths.journal_file);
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

/// 관찰 전용 경로 (변경 0건).
#[cfg(windows)]
pub fn run_shadow_step(session: &mut WatchSession) {
    use qt6_win32::RealWin32;

    let backend = RealWin32::new();
    let rows = session
        .engine
        .shadow(&backend, session.pid, !session.suspended);
    let confirmed = rows.iter().filter(|r| r.decision == "CONFIRMED_AD").count();
    session.confirmed_last = confirmed as u32;
    let main_missing = session.engine.main_missing();
    if confirmed > 0 || main_missing || session.rounds.is_multiple_of(12) {
        let dropped = dropped_delta(session);
        println!(
            "watch round {}: confirmed_ads={confirmed} mutations=0 main_missing={main_missing} dropped_since_last={dropped} max_round_ms={}",
            session.rounds,
            session.max_round_ms,
        );
    }
    session.last_status = session.layout_error.clone().unwrap_or_else(|| {
        if main_missing {
            "관찰 중 · 메인 창 미식별(판정 보류) · 변경 0건".to_string()
        } else {
            format!("관찰 중 · 광고 {confirmed}건 · 변경 0건")
        }
    });
}

/// 세션에서 트레이 표시 스냅샷을 만든다.
#[cfg(windows)]
pub fn tray_snapshot(session: &WatchSession) -> qt6_win32::TraySnapshot {
    qt6_win32::TraySnapshot {
        enabled: session.apply_mode,
        startup: crate::commands::startup::login_startup_registered(),
        hook_degraded: session.hook_events.is_none(),
        rounds: session.rounds,
        confirmed_ads: session.confirmed_last,
        hidden_total: session.hidden_total,
        restore_failures: session.restore_failures,
        main_missing: session.engine.main_missing(),
        last_status: session.last_status.clone(),
    }
}

/// 트레이 툴팁 동기화 + 메뉴 표시 스냅샷 게시.
#[cfg(windows)]
pub fn sync_tooltip(session: &mut WatchSession) {
    let snapshot = tray_snapshot(session);
    qt6_win32::set_tray_snapshot(snapshot.clone());
    if let Some((t, _)) = &session.tray {
        let tip = qt6_win32::tray_tooltip(&snapshot);
        if tip != session.last_tooltip {
            session.last_tooltip = tip.clone();
            t.set_tooltip(&tip);
        }
    }
}

/// 트레이 메뉴: 차단 모드 켜기/끄기 (지속 상태 뒤집기).
///
/// 켤 때는 1회 적용과 같은 빌드 검증을 거친다. 끌 때는 레이아웃 정리를
/// 멈추고 관찰만 유지한다.
#[cfg(windows)]
pub fn handle_menu_toggle_enabled(session: &mut WatchSession) {
    if session.apply_mode {
        session.apply_mode = false;
        session.layout_error = session.reflow.stop().err();
        session.last_status = "차단 중지 · 관찰 유지".to_string();
    } else if crate::runtime::verify_current_build(&session.profile, session.pid) {
        session.apply_mode = true;
        session.layout_error = None;
        session.last_status = "차단 시작".to_string();
    } else {
        session.suspended = true;
        session.suspend_streak = 0;
        session.last_status = "빌드 검증 실패: 차단 유지 중지".to_string();
    }
    if let Some((t, _)) = &session.tray {
        t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 트레이 메뉴: 로그인 자동 시작 등록 토글.
/// 현재 실행 모드를 그대로 등록한다 (차단 중이면 정리 모드, 관찰 중이면 관찰 모드).
#[cfg(windows)]
pub fn handle_menu_startup(session: &mut WatchSession) {
    use crate::commands::startup::{
        login_startup_registered, register_login_startup, unregister_login_startup,
    };
    if login_startup_registered() {
        match unregister_login_startup() {
            Ok(()) => session.last_status = "시작프로그램 해제됨".to_string(),
            Err(error) => session.last_status = format!("시작프로그램 해제 실패: {error}"),
        }
    } else {
        match register_login_startup(!session.apply_mode) {
            Ok(cmd) => session.last_status = format!("시작프로그램 등록됨: {cmd}"),
            Err(error) => session.last_status = format!("시작프로그램 등록 실패: {error}"),
        }
    }
    if let Some((t, _)) = &session.tray {
        t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 트레이 메뉴: 복원 실패 카운터 초기화.
#[cfg(windows)]
pub fn handle_menu_reset_failures(session: &mut WatchSession) {
    session.restore_failures = 0;
    session.last_status = "복원 실패 카운터 초기화".to_string();
    if let Some((t, _)) = &session.tray {
        t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 트레이 메뉴: 로그·설정 폴더 열기.
#[cfg(windows)]
pub fn handle_menu_open_logs(session: &mut WatchSession) {
    handle_menu_open_logs_with(session, qt6_win32::shell_open);
}

#[cfg(windows)]
pub(crate) fn handle_menu_open_logs_with(session: &mut WatchSession, open: fn(&str) -> bool) {
    let dir = session.paths.appdata_dir.to_string_lossy().into_owned();
    if !open(&dir) {
        session.last_status = "로그 폴더 열기 실패".to_string();
        if let Some((t, _)) = &session.tray {
            t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
        }
    }
}

/// 트레이 메뉴: GitHub 릴리스 페이지 열기.
#[cfg(windows)]
pub fn handle_menu_open_releases(session: &mut WatchSession) {
    handle_menu_open_releases_with(session, qt6_win32::shell_open);
}

#[cfg(windows)]
pub(crate) fn handle_menu_open_releases_with(session: &mut WatchSession, open: fn(&str) -> bool) {
    if !open(RELEASES_URL) {
        session.last_status = "릴리스 페이지 열기 실패".to_string();
        if let Some((t, _)) = &session.tray {
            t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
        }
    }
}

/// 트레이 메뉴 플래그 배분. `restore`/`apply`는 호출자(run_watch)가 직접
/// 처리하고, 나머지 여섯 메뉴를 각 핸들러로 보낸다. `open` 주입으로
/// 셸 부작용 없이 라우팅을 테스트한다.
#[cfg(windows)]
pub fn dispatch_menu(session: &mut WatchSession, menu: &MenuFlags, open: fn(&str) -> bool) {
    if menu.toggle_startup {
        handle_menu_startup(session);
    }
    if menu.toggle_enabled {
        handle_menu_toggle_enabled(session);
    }
    if menu.reset_failures {
        handle_menu_reset_failures(session);
    }
    if menu.open_logs {
        handle_menu_open_logs_with(session, open);
    }
    if menu.open_releases {
        handle_menu_open_releases_with(session, open);
    }
    if menu.check_update {
        handle_menu_check_update(session);
    }
}

/// 트레이 메뉴: 백그라운드 업데이트 확인. 결과는 다음 틱에 풍선으로 알린다.
#[cfg(windows)]
pub fn handle_menu_check_update(session: &mut WatchSession) {
    use crossbeam_channel::bounded;
    if session.update_check.is_some() {
        return;
    }
    if !qt6_app::update::try_begin_update() {
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 확인", "업데이트 작업이 이미 진행 중입니다.");
        }
        return;
    }
    let (tx, rx) = bounded::<String>(1);
    session.update_check = Some(rx);
    std::thread::spawn(move || {
        let message = match qt6_app::update::check_for_update() {
            Ok(manifest) => format!(
                "새 버전 v{}가 출시되었습니다. --update로 적용하세요.",
                manifest.version
            ),
            Err(qt6_app::update::UpdateError::NoUpdate) => {
                format!("이미 최신 버전입니다 ({}).", qt6_app::config::VERSION)
            }
            Err(error) => format!("업데이트 확인 실패: {error}"),
        };
        qt6_app::update::end_update();
        let _ = tx.send(message);
    });
}

/// 백그라운드 업데이트 확인 결과를 풍선으로 전달한다.
#[cfg(windows)]
pub fn poll_update_result(session: &mut WatchSession) {
    let message = session
        .update_check
        .as_ref()
        .and_then(|rx| rx.try_recv().ok());
    if let Some(message) = message {
        session.update_check = None;
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 확인", &message);
        }
        println!("watch: {message}");
    }
}

/// 후크 큐에서 지금까지 버려진 알림 수의 증가분.
/// 주기 로그용으로 호출하고, 호출 시점의 누적값을 세션에 기록한다.
#[cfg(windows)]
pub fn dropped_delta(session: &mut super::session::WatchSession) -> usize {
    let now = qt6_win32::dropped_count();
    let delta = now.saturating_sub(session.last_dropped);
    session.last_dropped = now;
    delta
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::session::WatchSession;
    use super::*;

    fn idle_session() -> WatchSession {
        let (stop_tx, _) = crossbeam_channel::bounded::<()>(1);
        let profile = qt6_core::LayoutProfile::parse_json(include_str!(
            "../../../../../profiles/beta-26.9.2.447.json"
        ))
        .expect("bundled profile parses");
        let appdata = std::env::temp_dir().join(format!("qt6adb-round-{}", std::process::id()));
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
            engine: qt6_engine::Engine::new(),
            retired: Vec::new(),
            confirmed_last: 0,
            hidden_total: 0,
            restore_failures: 0,
            update_check: None,
            reflow: qt6_app::reflow::ReflowRuntime::default(),
            paths: qt6_app::config::RuntimePaths {
                appdata_dir: appdata.clone(),
                settings_file: appdata.join("s.json"),
                profiles_file: appdata.join("p.json"),
                log_file: appdata.join("l.log"),
                journal_file: appdata.join("j.json"),
            },
            profile,
            hook_events: None,
            stop_tx,
            tray: None,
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

    static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn record_open(target: &str) -> bool {
        OPENED.lock().unwrap().push(target.to_string());
        // 실패로 돌려 셸 팝업 없이 라우팅·상태까지 검증한다.
        false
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

    #[test]
    fn dropped_delta_is_monotonic() {
        let mut session = idle_session();
        let first = dropped_delta(&mut session);
        let second = dropped_delta(&mut session);
        assert_eq!(second, 0, "no hook traffic in test");
        assert_eq!(first, second);
    }
}
