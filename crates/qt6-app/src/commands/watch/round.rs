//! 라운드 단계 (SRP: 한 틱의 입력·판정·적용을 작은 단위로 나눈다).
//!
//! ISP: 각 함수는 세션의 좁은 부분만 만진다. 호출 순서(오케스트레이션)는
//! `super::run_watch`가 소유한다.

#![allow(dead_code)]

use super::session::WatchSession;

/// 트레이 메뉴 펌프 결과.
#[derive(Default)]
pub struct MenuFlags {
    pub ordered: Vec<qt6_win32::TrayCommand>,
    pub apply: bool,
    pub restore: bool,
    pub toggle_startup: bool,
    pub toggle_enabled: bool,
    pub reset_failures: bool,
    pub open_logs: bool,
    pub open_releases: bool,
    pub check_update: bool,
    pub install_update: bool,
}

impl MenuFlags {
    /// 대기 틱에서 버려지던 클릭을 다음 유효 라운드로 이월한다.
    /// `ShowStatus`·`Quit`은 펌프 즉시 처리되므로 여기서 다루지 않는다.
    pub fn absorb(&mut self, other: MenuFlags) {
        self.ordered.extend(other.ordered);
        self.apply |= other.apply;
        self.restore |= other.restore;
        self.toggle_startup |= other.toggle_startup;
        self.toggle_enabled |= other.toggle_enabled;
        self.reset_failures |= other.reset_failures;
        self.open_logs |= other.open_logs;
        self.open_releases |= other.open_releases;
        self.check_update |= other.check_update;
        self.install_update |= other.install_update;
    }

    pub fn is_empty(&self) -> bool {
        self.ordered.is_empty()
            && !(self.apply
                || self.restore
                || self.toggle_startup
                || self.toggle_enabled
                || self.reset_failures
                || self.open_logs
                || self.open_releases
                || self.check_update
                || self.install_update)
    }

    fn for_command(command: qt6_win32::TrayCommand) -> Self {
        let mut flags = Self::default();
        match command {
            qt6_win32::TrayCommand::ApplyOnce => flags.apply = true,
            qt6_win32::TrayCommand::RestoreNow => flags.restore = true,
            qt6_win32::TrayCommand::ToggleStartup => flags.toggle_startup = true,
            qt6_win32::TrayCommand::ToggleEnabled => flags.toggle_enabled = true,
            qt6_win32::TrayCommand::ResetRestoreFailures => flags.reset_failures = true,
            qt6_win32::TrayCommand::OpenLogs => flags.open_logs = true,
            qt6_win32::TrayCommand::OpenReleases => flags.open_releases = true,
            qt6_win32::TrayCommand::CheckUpdate => flags.check_update = true,
            qt6_win32::TrayCommand::InstallUpdate => flags.install_update = true,
            _ => {}
        }
        flags
    }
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
            if !matches!(
                cmd,
                qt6_win32::TrayCommand::ShowStatus | qt6_win32::TrayCommand::Quit
            ) {
                flags.ordered.push(cmd);
            }
            match cmd {
                qt6_win32::TrayCommand::ApplyOnce => flags.apply = true,
                qt6_win32::TrayCommand::RestoreNow => flags.restore = true,
                qt6_win32::TrayCommand::ToggleStartup => flags.toggle_startup = true,
                qt6_win32::TrayCommand::ToggleEnabled => flags.toggle_enabled = true,
                qt6_win32::TrayCommand::ResetRestoreFailures => flags.reset_failures = true,
                qt6_win32::TrayCommand::OpenLogs => flags.open_logs = true,
                qt6_win32::TrayCommand::OpenReleases => flags.open_releases = true,
                qt6_win32::TrayCommand::CheckUpdate => flags.check_update = true,
                qt6_win32::TrayCommand::InstallUpdate => flags.install_update = true,
                qt6_win32::TrayCommand::ShowStatus => {
                    // 최근 한 줄만 띄우면 실패 시 exit 코드 문구만 보여
                    // 차단 상태와 헷갈린다. 헤더+최근 상태를 함께 보여준다.
                    t.notify(
                        "카카오톡 Qt6 광고 차단기",
                        &qt6_win32::tray_status_balloon(&tray_snapshot(session)),
                    );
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
    let interval = if session.pid == 0 {
        session.tick_ms.min(1000)
    } else {
        session.tick_ms
    };
    let due_full = session.last_full.elapsed().as_millis() as u64 >= interval;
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

    set_blocking_intent(session, false);
    let tray = &session.tray;
    session.layout_error = session
        .reflow
        .stop_with(|| {
            if let Some((t, _)) = tray {
                t.pump();
            }
        })
        .err();
    session.reflow_retry.reset();
    let mut backend = RealWin32::new();
    let recs = session
        .engine
        .restore(&mut backend, session.pid, session.start);
    persist_journal(session);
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

/// Preserve click order and repeated toggles; coalesce only the final UI apply.
#[cfg(windows)]
pub fn process_menu(
    session: &mut WatchSession,
    menu: MenuFlags,
    open: fn(&str) -> bool,
) -> RoundPlan {
    let menus = if menu.ordered.is_empty() {
        vec![menu]
    } else {
        menu.ordered
            .into_iter()
            .map(MenuFlags::for_command)
            .collect()
    };
    let mut explicit = false;
    for menu in menus {
        dispatch_menu(session, &menu, open);
        if session.pid == 0 {
            if menu.restore {
                set_blocking_intent(session, false);
            }
            if menu.apply {
                set_blocking_intent(session, true);
            }
        } else if menu.restore {
            handle_menu_restore(session);
        }
        if menu.restore || menu.toggle_enabled {
            explicit = false;
        }
        if menu.apply && session.pid != 0 {
            explicit = plan_round(session, true).menu_round;
        }
    }
    let mut plan = plan_round(session, false);
    plan.menu_round = explicit && plan.do_apply;
    plan
}

/// 트레이 메뉴 1회 적용(명시적 승인 — 검증·게이트는 그대로)을 반영해
/// 이번 라운드의 적용 여부를 결정한다.
#[cfg(windows)]
pub fn plan_round(session: &mut WatchSession, menu_apply: bool) -> RoundPlan {
    plan_round_with(session, menu_apply, crate::runtime::verify_current_build)
}

#[cfg(windows)]
fn plan_round_with(
    session: &mut WatchSession,
    menu_apply: bool,
    verify: impl FnOnce(&qt6_core::LayoutProfile, u32) -> bool,
) -> RoundPlan {
    let mut menu_round = false;
    if menu_apply {
        if session.suspended {
            session.last_status = "검증 대기 중: 적용 보류".to_string();
            if let Some((t, _)) = &session.tray {
                t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
            }
        } else if !verify(&session.profile, session.pid) {
            session.last_status = "빌드 검증 실패: 적용 보류".to_string();
            if let Some((t, _)) = &session.tray {
                t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
            }
            session.suspended = true;
            session.suspend_streak = 0;
        } else {
            // 명시적 재적용: 실패 이력·백오프·차단기 래치 없이 바로 다시 시도한다.
            session.engine.reset_respawn_circuit();
            set_blocking_intent(session, true);
            session.layout_error = None;
            session.reflow_retry.reset();
            menu_round = true;
        }
    }
    RoundPlan {
        do_apply: session.apply_mode && !session.suspended && session.pid != 0,
        menu_round,
    }
}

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
        let message = format!("복원 기록 저장 실패: {error}");
        qt6_app::log::log_event(&session.paths.log_file, &message);
        if let Some((tray, _)) = &session.tray {
            tray.notify("복원 기록 저장 실패", &message);
        }
        session.persistence_error = Some(message);
        return false;
    }
    true
}

/// 레거시 외부 은닉 경로 (`--no-reflow`).
///
/// 반환 `true`면 리스폰 회로가 열려 이번 라운드를 건너뛰어야 한다
/// (원본의 `continue`와 동일 — 툴팁 동기화도 건너뛴다).
#[cfg(windows)]
pub fn run_legacy_apply_step(session: &mut WatchSession, menu_round: bool) -> bool {
    use qt6_win32::RealWin32;

    if session.suspended || !session.apply_mode || session.pid == 0 {
        return true;
    }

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
        persist_journal(session);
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
        if !persist_journal(session) {
            let _ = session
                .engine
                .restore(&mut backend, session.pid, session.start);
            session.suspended = true;
            return true;
        }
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
            session.rounds, session.max_round_ms,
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
        last_status: match &session.persistence_error {
            Some(error) => format!("{} · {error}", session.last_status),
            None => session.last_status.clone(),
        },
        layout_mode: !session.no_reflow,
        layout_active: session.reflow.is_holding() && session.layout_error.is_none(),
        update_available: session.update_available.clone(),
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
    if session.pid == 0 {
        set_blocking_intent(session, !session.apply_mode);
        session.last_status = super::session::WAITING_STATUS.to_string();
        return;
    }
    if session.apply_mode {
        set_blocking_intent(session, false);
        session.layout_error = session.stop_reflow().err();
        session.reflow_retry.reset();
        session.last_status = "차단 중지 · 관찰 유지".to_string();
    } else if crate::runtime::verify_current_build(&session.profile, session.pid) {
        enable_blocking_verified(session);
    } else {
        session.suspended = true;
        session.suspend_streak = 0;
        session.last_status = "빌드 검증 실패: 차단 유지 중지".to_string();
    }
    if let Some((t, _)) = &session.tray {
        t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 전체 빌드 검증을 통과한 뒤 차단을 켠다.
///
/// 방금 검증을 통과했으므로 이전 드리프트로 남은 보류(`suspended`)도 푼다.
/// 풀지 않으면 "차단 시작" 뒤 드리프트 검사 3회(약 90초)까지 적용이 멈춘다.
#[cfg(windows)]
pub fn enable_blocking_verified(session: &mut WatchSession) {
    set_blocking_intent(session, true);
    session.suspended = false;
    session.suspend_streak = 0;
    session.layout_error = None;
    session.reflow_retry.reset();
    session.last_status = "차단 시작".to_string();
}

/// 트레이 메뉴: 로그인 자동 시작 등록 토글.
/// 사용자가 고른 실행 모드를 등록한다 (차단을 켜 두었으면 정리 모드, 껐으면
/// 관찰 모드). 일시적인 정리 실패는 등록 모드에 영향을 주지 않는다.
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
        // 모드는 명령줄에 고정하지 않는다: 재부팅 시 영속 의도를 따른다.
        match register_login_startup() {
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
    if menu.install_update {
        handle_menu_install_update_with(session, spawn_update_process);
    }
}

/// 업데이트 설치 프로세스(`--update`)를 띄운다. 그 프로세스가 이 상주
/// 감시기에 복원·종료를 요청하고(`watch-stop.request`), 교체 뒤 새 버전을
/// 다시 실행한다. 실패하면 이전 버전 상주를 다시 띄운다 (`update_cmd`).
#[cfg(windows)]
fn spawn_update_process() -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .arg("--update")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

/// 트레이 메뉴: 확인된 새 버전 설치. `spawn` 주입으로 프로세스 없이 테스트한다.
#[cfg(windows)]
pub(crate) fn handle_menu_install_update_with(
    session: &mut WatchSession,
    spawn: fn() -> std::io::Result<()>,
) {
    let Some(version) = session.update_available.clone() else {
        session.last_status = "먼저 [업데이트 확인]으로 새 버전을 확인하세요".to_string();
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 설치", &session.last_status);
        }
        return;
    };
    session.last_status = match spawn() {
        Ok(()) => {
            qt6_app::log::log_event(
                &session.paths.log_file,
                &format!("update install requested from tray: v{version}"),
            );
            format!("v{version} 설치를 시작합니다: 복원 후 종료하고 새 버전으로 다시 시작합니다")
        }
        Err(error) => format!("업데이트 설치 시작 실패: {error}"),
    };
    if let Some((t, _)) = &session.tray {
        t.notify("업데이트 설치", &session.last_status);
    }
}

/// 트레이 메뉴: 백그라운드 업데이트 확인. 결과는 다음 틱에 풍선으로 알린다.
#[cfg(windows)]
pub fn handle_menu_check_update(session: &mut WatchSession) {
    use crossbeam_channel::bounded;
    if session.update_check.is_some() {
        if let Some((t, _)) = &session.tray {
            t.notify(
                "업데이트 확인",
                "이미 확인 중입니다. 결과는 잠시 후 알려드립니다.",
            );
        }
        return;
    }
    if !qt6_app::update::try_begin_update() {
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 확인", "업데이트 작업이 이미 진행 중입니다.");
        }
        return;
    }
    let (tx, rx) = bounded::<UpdateCheckResult>(1);
    session.update_check = Some(rx);
    std::thread::spawn(move || {
        let result = match qt6_app::update::check_for_update() {
            Ok(manifest) => UpdateCheckResult {
                message: format!(
                    "새 버전 v{}가 출시되었습니다. 트레이 [업데이트 설치]로 복원·종료 후 업데이트합니다.",
                    manifest.version
                ),
                available: Some(manifest.version),
                up_to_date: false,
            },
            Err(qt6_app::update::UpdateError::NoUpdate) => UpdateCheckResult {
                message: format!("이미 최신 버전입니다 ({}).", qt6_app::config::VERSION),
                available: None,
                up_to_date: true,
            },
            Err(error) => UpdateCheckResult {
                message: format!("업데이트 확인 실패: {error}"),
                available: None,
                up_to_date: false,
            },
        };
        qt6_app::update::end_update();
        let _ = tx.send(result);
    });
}

/// 백그라운드 업데이트 확인 결과: 풍선 문구 + 설치 가능한 새 버전.
#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub message: String,
    pub available: Option<String>,
    /// 최신 확인 (이전에 찾은 새 버전 표시를 지운다).
    pub up_to_date: bool,
}

/// 백그라운드 업데이트 확인 결과를 풍선으로 전달한다.
#[cfg(windows)]
pub fn poll_update_result(session: &mut WatchSession) {
    let result = session
        .update_check
        .as_ref()
        .and_then(|rx| rx.try_recv().ok());
    if let Some(UpdateCheckResult {
        message,
        available,
        up_to_date,
    }) = result
    {
        session.update_check = None;
        // 확인 실패는 이전에 찾은 새 버전을 지우지 않는다 (일시 네트워크 오류).
        if available.is_some() || up_to_date {
            session.update_available = available;
        }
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
        assert_eq!(session.last_status, "복원 실패 카운터 초기화");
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
        qt6_app::settings::AppSettings::load(&session.paths.settings_file).blocking_enabled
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
        assert!(
            tray_snapshot(&session)
                .last_status
                .contains("설정 저장 실패")
        );
    }

    #[test]
    fn layout_mode_snapshot_reports_layout_state() {
        // ISSUE-003: 기본 경로는 창 카운터가 아니라 레이아웃 정리 상태를 보인다.
        let mut session = idle_session();
        session.apply_mode = true;
        let snapshot = tray_snapshot(&session);
        assert!(snapshot.layout_mode);
        assert!(!snapshot.layout_active, "헬퍼가 없으면 정리 대기");
        assert!(qt6_win32::tray_tooltip(&snapshot).contains("레이아웃 정리 대기"));
        session.no_reflow = true;
        assert!(!tray_snapshot(&session).layout_mode);
    }

    fn spawn_ok() -> std::io::Result<()> {
        Ok(())
    }

    fn spawn_fail() -> std::io::Result<()> {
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
}
