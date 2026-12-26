//! 트레이 메뉴 수집·배분 (SRP: 클릭 수신과 핸들러 라우팅만 담당).
//!
//! ISP: 호출자(`super::plan`)는 `pump_tray`·`dispatch_menu`의 좁은 인터페이스만
//! 쓴다. 적용 판정·라운드 실행·업데이트 확인의 상세는 다른 모듈이 소유한다.

use super::super::session::WatchSession;
use super::intent::{persist_journal, set_blocking_intent};
use super::tray_sync::tray_snapshot;
use super::update_round::{
    handle_menu_check_update, handle_menu_install_update_with, spawn_update_process,
};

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

    pub(crate) fn for_command(command: qt6_win32::TrayCommand) -> Self {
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

/// 다시 실행했을 때 기존 아이콘이 띄우는 안내 첫 줄.
#[cfg(windows)]
pub const ANNOUNCE_RUNNING_HINT: &str = "이 아이콘을 오른쪽 클릭하면 메뉴가 열립니다.";

/// 트레이 메시지 펌프 + 메뉴 명령 수신.
#[cfg(windows)]
pub fn pump_tray(session: &WatchSession) -> MenuFlags {
    let mut flags = MenuFlags::default();
    if let Some((t, rx)) = &session.tray {
        t.pump();
        while let Ok(cmd) = rx.try_recv() {
            if !matches!(
                cmd,
                qt6_win32::TrayCommand::ShowStatus
                    | qt6_win32::TrayCommand::Quit
                    | qt6_win32::TrayCommand::AnnounceRunning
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
                qt6_win32::TrayCommand::AnnounceRunning => {
                    // 더블클릭으로 다시 실행됨: 새 창 대신 여기 아이콘을 가리킨다.
                    t.notify(
                        "이미 실행 중입니다",
                        &format!(
                            "{ANNOUNCE_RUNNING_HINT}\n{}",
                            qt6_win32::tray_status_balloon(&tray_snapshot(session))
                        ),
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

/// 트레이 메뉴: 수동 복원.
#[cfg(windows)]
pub fn handle_menu_restore(session: &mut WatchSession) {
    restore_blocking_with(session, &mut qt6_win32::RealWin32::new());
}

#[cfg(windows)]
fn restore_blocking_with(session: &mut WatchSession, backend: &mut impl qt6_win32::Win32Backend) {
    set_blocking_intent(session, false);
    let layout_was_active = session.reflow.is_holding();
    let stop_result = session.stop_reflow();
    session.layout_error =
        qt6_app::reflow::confirm_restore(&session.paths.appdata_dir, stop_result).err();
    session.reflow_retry.reset();
    let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
    session.retired.extend(session.engine.prepare_generation(
        session.pid,
        session.start,
        live.as_ref(),
    ));
    let recs = session.engine.restore(backend, session.pid, session.start);
    let saved = persist_journal(session);
    let restored = recs
        .iter()
        .filter(|r| r.status == qt6_engine::RestoreStatus::Restored)
        .count();
    let failed = recs
        .iter()
        .filter(|r| r.status == qt6_engine::RestoreStatus::Failed)
        .count();
    session.restore_failures = session.restore_failures.saturating_add(failed as u32);
    let summary = qt6_app::exit_report::summarize_pause(
        layout_was_active,
        session.layout_error.as_deref(),
        restored,
        failed,
        saved,
    );
    session.last_status = summary.message;
    if !summary.restored_ok {
        qt6_app::log::log_event(&session.paths.log_file, &session.last_status);
    }
    if let Some((t, _)) = &session.tray {
        let level = if summary.restored_ok {
            qt6_win32::NotifyLevel::Info
        } else {
            qt6_win32::NotifyLevel::Warning
        };
        t.notify_with(level, "카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 트레이 메뉴: 차단 모드 켜기/끄기 (지속 상태 뒤집기).
///
/// 켤 때는 1회 적용과 같은 빌드 검증을 거친다. 끌 때는 레이아웃 정리를
/// 멈추고 관찰만 유지한다.
#[cfg(windows)]
pub fn handle_menu_toggle_enabled(session: &mut WatchSession) {
    handle_menu_toggle_enabled_with(session, &mut qt6_win32::RealWin32::new());
}

#[cfg(windows)]
pub(super) fn handle_menu_toggle_enabled_with(
    session: &mut WatchSession,
    backend: &mut impl qt6_win32::Win32Backend,
) {
    if session.pid == 0 {
        set_blocking_intent(session, !session.apply_mode);
        session.last_status = super::super::session::WAITING_STATUS.to_string();
        return;
    }
    if session.apply_mode {
        restore_blocking_with(session, backend);
        return;
    } else if crate::runtime::verify_current_build(&session.profile, session.pid) {
        enable_blocking_verified(session);
    } else {
        session.suspended = true;
        session.suspend_streak = 0;
        session.last_status = BUILD_VERIFY_FAILED_STATUS.to_string();
        if let Some((t, _)) = &session.tray {
            t.warn("카카오톡 Qt6 광고 차단기", &session.last_status);
        }
        return;
    }
    if let Some((t, _)) = &session.tray {
        t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 메뉴로 차단을 켜거나 다시 정리하려 했지만 카카오톡 빌드 검증에 실패했을 때.
pub const BUILD_VERIFY_FAILED_STATUS: &str = "지원 확인되지 않은 카카오톡 버전이라 차단을 켜지 않았습니다 · 메뉴 [업데이트 확인]으로 새 차단기를 확인하세요";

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
    session.engine.reset_respawn_circuit();
    session.last_status = "차단을 켰습니다".to_string();
}

/// 트레이 메뉴: 로그인 자동 시작 등록 토글.
/// 사용자가 고른 실행 모드를 등록한다 (차단을 켜 두었으면 정리 모드, 껐으면
/// 관찰 모드). 일시적인 정리 실패는 등록 모드에 영향을 주지 않는다.
#[cfg(windows)]
pub fn handle_menu_startup(session: &mut WatchSession) {
    use crate::commands::startup::{
        login_startup_registered, register_login_startup, unregister_login_startup,
    };
    // 사용자 문구에는 등록 명령줄(실행 경로)을 넣지 않는다: 로그에만 남긴다.
    let result = if login_startup_registered() {
        unregister_login_startup()
            .map(|()| "Windows 시작 시 자동 실행을 껐습니다".to_string())
            .map_err(|error| format!("자동 실행 해제 실패: {error}"))
    } else {
        // 모드는 명령줄에 고정하지 않는다: 재부팅 시 영속 의도를 따른다.
        register_login_startup()
            .map(|cmd| {
                qt6_app::log::log_event(
                    &session.paths.log_file,
                    &format!("startup registered: {cmd}"),
                );
                "Windows 시작 시 자동 실행을 켰습니다. 로그인하면 트레이에서 조용히 시작합니다"
                    .to_string()
            })
            .map_err(|error| format!("자동 실행 등록 실패: {error}"))
    };
    // 다운로드·임시 폴더에서 등록하면 폴더 정리로 경로가 끊긴다 (UX-015).
    let volatile = result.is_ok() && login_startup_registered();
    let hint = volatile
        .then(crate::commands::startup::volatile_location_hint)
        .flatten();
    let result = match (result, hint) {
        (Ok(message), Some(hint)) => Err(format!("{message}\n⚠ {hint}")),
        (result, _) => result,
    };
    let level = if result.is_ok() {
        qt6_win32::NotifyLevel::Info
    } else {
        qt6_win32::NotifyLevel::Warning
    };
    session.last_status = result.unwrap_or_else(|error| error);
    if let Some((t, _)) = &session.tray {
        t.notify_with(level, "카카오톡 Qt6 광고 차단기", &session.last_status);
    }
}

/// 트레이 메뉴: 복원 실패 카운터 초기화.
#[cfg(windows)]
pub fn handle_menu_reset_failures(session: &mut WatchSession) {
    session.restore_failures = 0;
    session.last_status = "복원 실패 기록을 지웠습니다".to_string();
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
            t.warn("로그 폴더 열기 실패", &session.last_status);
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
            t.warn("릴리스 페이지 열기 실패", &session.last_status);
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
