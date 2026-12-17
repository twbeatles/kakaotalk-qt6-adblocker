//! 상주 세션 시작 (SRP: 탐색·검증·후크·트레이 설치만 담당).
//!
//! 실패 조건에서는 기존 동작대로 프로세스를 종료한다. 시작 후의 주기
//! 관리(드리프트·재탐색·정리)는 `super::lifecycle`이 소유한다.

use std::time::{Duration, Instant};

use qt6_core::LayoutProfile;

use super::WatchSession;
use super::policy::{WAITING_STATUS, on_end_session, resolve_apply_mode, session_mode_label};
use crate::cli::Cli;

impl WatchSession {
    /// 초기 탐색·검증·후크·트레이 설치까지 수행한다.
    /// 실패 조건에서는 기존 동작대로 프로세스를 종료한다.
    #[cfg(windows)]
    pub fn begin(profile: &LayoutProfile, cli: &Cli) -> Self {
        use crossbeam_channel::bounded;

        crate::runtime::instance::guard_watcher_instance();
        match qt6_app::update::launch_pending_recovery() {
            Ok(true) => crate::runtime::exit_code_for(0),
            Err(error) => {
                let message = format!(
                    "완료되지 않은 업데이트를 복구하지 못했습니다: {error}. 최신 ZIP의 업데이터로 다시 시도하세요."
                );
                if crate::runtime::ensure_console() {
                    eprintln!("{message}");
                } else {
                    qt6_win32::show_message_box("카카오톡 Qt6 광고 차단기", &message, true);
                }
                crate::runtime::exit_code_for(5);
            }
            Ok(false) => {}
        }
        let (_config_guard, _config_scope) = match qt6_win32::ConfigMutex::acquire_cross_session() {
            Ok(pair) => pair,
            Err(_) => {
                eprintln!("error: configuration is busy (another instance holds it)");
                crate::runtime::exit_code_for(6);
            }
        };
        // 가드는 세션 전체에 유지해야 하므로 의도적으로 해제하지 않는다.
        std::mem::forget(_config_guard);

        // 트레이 모드: `--tray` 강제, 또는 콘솔 없는 실행(더블클릭·로그인).
        let mut has_console = crate::runtime::ensure_console();
        if cli.tray && has_console {
            // 상주 시작: 콘솔을 떼어 터미널 프롬프트에 복귀시킨다.
            unsafe {
                let _ = windows::Win32::System::Console::FreeConsole();
            }
            has_console = false;
        }
        let tray_mode = cli.tray || !has_console;
        let _ = has_console;
        let paths = qt6_app::config::runtime_paths();
        // 크래시 잔재 tmp 청소: 원자 저장 실패분이 쌓이지 않게 상주 시작 시
        // 1회 치운다. 판독 경로는 고정 파일명만 보므로 잔재 오독은 없다
        // (ISSUE-031). 읽기 전용 진단(`--self-check` 등)에서는 호출하지 않는다.
        let swept_tmps = qt6_app::update::sweep_stale_appdata_tmps(&paths.appdata_dir);
        if swept_tmps > 0 {
            qt6_app::log::log_event(
                &paths.log_file,
                &format!("startup swept {swept_tmps} stale atomic tmp file(s)"),
            );
        }
        // 세션 헤더: 문의 대응 시 시점·모드·프로파일을 한 줄로 확인한다 (경로·창 제목 없음).
        qt6_app::log::log_event(
            &paths.log_file,
            &format!(
                "session start version={} mode={} profile={}",
                qt6_app::config::VERSION,
                session_mode_label(tray_mode, cli.shadow),
                profile.profile_id,
            ),
        );
        if _config_scope == qt6_win32::MutexScope::Local {
            qt6_app::log::log_event(
                &paths.log_file,
                "config guard: Local mutex with a shared settings file lock",
            );
        }
        // 이전 실행이 남긴 중지 요청은 이번 세션(대기 포함)을 끝내면 안 된다.
        // 스레드가 창을 만들기 전에 데스크톱을 바인딩한다: SetThreadDesktop은
        // 창 생성 뒤에는 실패하므로 트레이 설치보다 먼저 수행해야 한다.
        match qt6_win32::ensure_default_desktop() {
            Ok(()) => qt6_app::log::log_event(&paths.log_file, "desktop binding: WinSta0\\default"),
            Err(error) => qt6_app::log::log_event(
                &paths.log_file,
                &format!("desktop binding unavailable: {error}"),
            ),
        }
        // 구버전이 명령줄에 고정한 관찰 모드(`--tray --shadow`)를 영속 의도로
        // 옮긴다. 이번 실행의 `--shadow`는 이 등록에서 그대로 따른다.
        // Recover any earlier registry transaction before checking for legacy registration.
        // Console launches keep their explicit CLI mode.
        let persisted = match crate::commands::startup::read_startup_settings() {
            Ok(settings) => {
                let migrated = crate::commands::startup::migrate_legacy_startup_mode();
                !migrated && settings.blocking_enabled
            }
            Err(error) => {
                qt6_app::log::log_event(
                    &paths.log_file,
                    &format!("설정을 확인하지 못했습니다. 관찰 모드로 시작합니다: {error}"),
                );
                false
            }
        };
        let apply_mode = resolve_apply_mode(cli.apply, tray_mode, persisted);
        let paused_by_user = tray_mode && cli.apply && !apply_mode;
        // 로그인 자동 시작 자가 복구: 폴더 이동·재다운로드로 등록 경로가
        // 깨졌으면 이번 실행 경로로 고쳐 다음 재부팅에 실행되게 한다.
        // (작업 관리자에서 끈 경우는 외부 의도로 보고 손대지 않는다.)
        if let Some(command) = crate::commands::startup::heal_login_startup_if_wanted() {
            println!("startup healed: {command}");
        }

        // 트레이를 먼저 설치한다: 카카오톡을 기다리는 동안에도 아이콘으로
        // 상태를 보이고 메뉴로 종료할 수 있어야 한다 (실패하면 헤드리스).
        let tray = if tray_mode {
            match qt6_win32::TrayHandle::install("카카오톡 Qt6 광고 차단기") {
                Ok(pair) => Some(pair),
                Err(e) => {
                    eprintln!("warning: tray unavailable ({e}); running headless");
                    None
                }
            }
        } else {
            None
        };
        let next_tray_retry = if tray_mode && tray.is_none() {
            Some(Instant::now() + Duration::from_secs(30))
        } else {
            None
        };
        if tray.is_some() {
            qt6_win32::set_end_session_handler(on_end_session);
        }

        // 상주(트레이) 모드는 카카오톡이 아직 없으면 기다린다: 로그인 자동
        // 시작은 카카오톡보다 먼저 뜰 수 있다. 콘솔 실행은 기존대로 종료한다.
        let pid = match crate::runtime::discover_target_pid() {
            Some(p) => p,
            None if tray_mode => 0,
            None => {
                eprintln!("error: KakaoTalkUI.exe not running");
                crate::runtime::exit_code_for(6);
            }
        };
        if qt6_win32::find_pids_by_name(qt6_win32::KAKAO_QT6_EXE).len() > 1 {
            println!("watch: multiple KakaoTalkUI.exe instances; monitoring pid={pid}");
            qt6_app::log::log_event(
                &paths.log_file,
                &format!("multiple targets detected; monitoring pid={pid}"),
            );
            if let Some((t, _)) = &tray {
                t.notify(
                    "카카오톡 Qt6 광고 차단기",
                    &format!("카카오톡이 2개 이상 실행 중입니다. pid={pid}만 관리합니다"),
                );
            }
        }
        // 미검증 빌드: 콘솔은 변경 없이 종료(3), 상주는 관찰만 하며 남는다
        // (카카오톡 자체 업데이트 뒤 로그인마다 조용히 사라지지 않게).
        let mut suspended = pid == 0;
        if apply_mode && pid != 0 && !crate::runtime::verify_current_build(profile, pid) {
            // 지문을 남긴다: 새 릴리스의 핀 후보 (`docs/PROFILE_UPDATE.md` 참조).
            if let Some(observed) = crate::runtime::observe_build(pid) {
                qt6_app::log::log_event(
                    &paths.log_file,
                    &format!(
                        "unverified build pid={pid}: {} — observe only",
                        crate::runtime::describe_observed(&observed)
                    ),
                );
            }
            if !tray_mode {
                eprintln!("error: unverified build (hash/signature/path mismatch) — no touch");
                crate::runtime::exit_code_for(3);
            }
            eprintln!("warning: unverified build (hash/signature/path mismatch) — observe only");
            suspended = true;
        }
        // 후크 전용 스레드 기동(내부 최대 5초 대기)과 아래 초기화·검증을 겹쳐
        // 시작 지연을 줄인다. 결과는 실제 필요 지점에서 합류한다.
        let (stop_tx, stop_rx) = bounded::<()>(1);
        let hook_join = (pid != 0)
            .then(|| std::thread::spawn(move || qt6_win32::spawn_hook_thread(pid, 256, stop_rx)));
        unsafe {
            let _ = windows::Win32::System::Console::SetConsoleCtrlHandler(
                Some(crate::runtime::watch_ctrl_handler),
                true,
            );
        }
        // 데스크톱 바인딩은 트레이 창 생성 전(begin 초반)으로 이동했다.
        let mut engine = qt6_engine::Engine::new();
        engine.profile_rule = Some(profile.rules.bottom_banner.clone());
        engine.profile_allows_mutation = profile.allow_mutation;
        // 이전 세션의 비정상 종료 흔적: 복원 없이 끝난 내부 변경이 남아 있을
        // 수 있으므로 잔재 헬퍼 정리를 시도하고 재시작 권고를 남긴다.
        if let Some(stale) = qt6_app::reflow::detect_unclean_shutdown(&paths.appdata_dir) {
            println!(
                "watch: previous session ended without restore (session {stale}); asking stale helper to detach"
            );
            qt6_app::reflow::nudge_stale_helper_to_restore(
                &paths.appdata_dir,
                Duration::from_secs(5),
            );
            let notice = "이전 실행이 비정상 종료되어 레이아웃 잔재 가능: 광고 영역이 이상하면 카카오톡 재시작";
            qt6_app::log::log_event(&paths.log_file, notice);
            println!("watch: {notice}");
            let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
            if qt6_app::reflow::prune_superseded_stale_state(&paths.appdata_dir, live.as_ref()) {
                qt6_app::log::log_event(
                    &paths.log_file,
                    "stale reflow state pruned (target restarted)",
                );
            }
        }
        let reflow = qt6_app::reflow::ReflowRuntime::default();
        if let Err(error) = engine.load_journal(&paths.journal_file) {
            let message = format!("복원 기록을 읽지 못했습니다. 변경을 중단합니다: {error}");
            qt6_app::log::log_event(&paths.log_file, &message);
            if tray_mode {
                qt6_win32::show_message_box("카카오톡 Qt6 광고 차단기", &message, true);
            } else {
                eprintln!("{message}");
            }
            drop(tray);
            crate::runtime::exit_code_for(5);
        }
        let start = qt6_win32::process_start_time(pid).unwrap_or(0);

        // 위에서 미리 기동한 후크 설치에 합류한다 (COM MTA + 메시지 펌프).
        // 설치 실패 시 주기 재평가 폴백으로 동작한다.
        let hook_events = hook_join.and_then(|thread| thread.join().unwrap_or(None));
        if hook_events.is_none() {
            eprintln!("warning: WinEventHook unavailable; falling back to periodic polling");
        }

        let tick_ms = cli.interval_ms.max(1000);
        let last_full = Instant::now()
            .checked_sub(Duration::from_secs(3600))
            .unwrap_or_else(Instant::now);
        let last_drift_check = Instant::now();

        if let Some((t, _)) = &tray {
            t.notify(
                "카카오톡 Qt6 광고 차단기",
                if pid == 0 {
                    WAITING_STATUS
                } else if suspended {
                    "지원 확인되지 않은 카카오톡 빌드: 관찰만 합니다 (변경 없음)"
                } else if paused_by_user {
                    "차단이 꺼진 상태로 시작했습니다. 트레이 [차단 켜기]로 다시 켭니다"
                } else if apply_mode {
                    "백그라운드에서 광고를 감시·차단합니다"
                } else {
                    "백그라운드에서 관찰 중입니다 (변경 없음)"
                },
            );
        }

        println!(
            "watch: pid={pid} mode={} tray={} (Ctrl+C to stop and restore)",
            if apply_mode { "apply" } else { "shadow" },
            if tray_mode { "on" } else { "off" }
        );
        qt6_app::log::log_event(
            &paths.log_file,
            &format!(
                "watch started target_pid={pid} mode={} tray={}",
                if apply_mode { "apply" } else { "shadow" },
                if tray_mode { "on" } else { "off" }
            ),
        );

        // apply_mode는 메뉴 조작으로 바뀔 수 있어 세션에 보관한다.
        Self {
            pid,
            start,
            apply_mode,
            tray_mode,
            suspended,
            suspend_streak: 0,
            rounds: 0,
            tick_ms,
            no_reflow: cli.no_reflow,
            last_full,
            last_drift_check,
            last_status: String::from(if pid == 0 {
                WAITING_STATUS
            } else {
                "감시 시작"
            }),
            last_tooltip: String::new(),
            layout_error: None,
            persistence_error: None,
            last_dropped: 0,
            max_round_ms: 0,
            engine,
            retired: Vec::new(),
            confirmed_last: 0,
            hidden_total: 0,
            restore_failures: 0,
            update_check: None,
            update_available: None,
            reflow,
            reflow_retry: qt6_app::reflow::ReflowRetry::default(),
            paths,
            profile: profile.clone(),
            hook_events,
            next_tray_retry,
            stop_tx,
            tray,
        }
    }
}
