//! 상주 세션 상태 (SRP: watch 루프의 가변 상태를 한 곳에 모은다).
//!
//! ISP: 라운드 단계(`super::round`)는 이 구조체의 좁은 메서드만 호출한다.

#![allow(dead_code)]

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use qt6_core::LayoutProfile;
use qt6_engine::Engine;

use crate::cli::Cli;

/// 상주 루프의 모든 가변 상태. `run_watch`의 지역 변수 묶음이다.
pub struct WatchSession {
    pub pid: u32,
    pub start: u64,
    /// 사용자 의도: 차단(정리)을 원하는가. CLI·트레이 메뉴로만 바뀐다.
    /// 런타임 실패는 `layout_error`·`reflow_retry`로 표현하고 이 값을
    /// 건드리지 않는다 (시작프로그램 등록 등 영구 설정이 이 값을 따른다).
    pub apply_mode: bool,
    pub tray_mode: bool,
    pub suspended: bool,
    pub suspend_streak: u32,
    pub rounds: u64,
    pub tick_ms: u64,
    pub no_reflow: bool,
    pub last_full: Instant,
    pub last_drift_check: Instant,
    pub last_status: String,
    pub last_tooltip: String,
    pub layout_error: Option<String>,
    /// 마지막으로 보고한 후크 드롭 누적값 (증가분 계산용).
    pub last_dropped: usize,
    /// 관측된 라운드 최대 소요(ms). 시간 예산 진단용으로만 쓴다.
    pub max_round_ms: u128,
    pub engine: Engine,
    /// 타깃 재시작 시 정리된 구세대 보고. 종료 시 복원 보고에 합친다.
    pub retired: Vec<qt6_engine::RestoreRecord>,
    /// 최근 라운드 확정 광고 수 (트레이 표시용).
    pub confirmed_last: u32,
    /// 누적 은닉 수 (레거시 경로, 트레이 표시용).
    pub hidden_total: u32,
    /// 누적 복원 실패 수 (트레이 표시·초기화용).
    pub restore_failures: u32,
    /// 백그라운드 업데이트 확인 결과 수신단.
    pub update_check: Option<crossbeam_channel::Receiver<super::round::UpdateCheckResult>>,
    /// 마지막 확인에서 찾은 새 버전 (트레이 [업데이트 설치] 대상).
    pub update_available: Option<String>,
    pub reflow: qt6_app::reflow::ReflowRuntime,
    /// 레이아웃 정리 실패 시 백오프 재시도 상태.
    pub reflow_retry: qt6_app::reflow::ReflowRetry,
    pub paths: qt6_app::config::RuntimePaths,
    pub profile: LayoutProfile,
    pub hook_events: Option<Receiver<qt6_win32::WinEvent>>,
    /// 로그인 직후 트레이 설치 실패 시 다음 재시도 시점. 성공·불필요 시 `None`.
    pub next_tray_retry: Option<Instant>,
    pub stop_tx: Sender<()>,
    pub tray: Option<(qt6_win32::TrayHandle, Receiver<qt6_win32::TrayCommand>)>,
}

impl WatchSession {
    /// 초기 탐색·검증·후크·트레이 설치까지 수행한다.
    /// 실패 조건에서는 기존 동작대로 프로세스를 종료한다.
    #[cfg(windows)]
    pub fn begin(profile: &LayoutProfile, cli: &Cli) -> Self {
        use crossbeam_channel::bounded;

        crate::runtime::guard_single_instance();
        let _config_guard = match qt6_win32::ConfigMutex::acquire() {
            Ok(g) => g,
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
        let _ = std::fs::remove_file(paths.watch_stop_request());
        // 구버전이 명령줄에 고정한 관찰 모드(`--tray --shadow`)를 영속 의도로
        // 옮긴다. 이번 실행의 `--shadow`는 이 등록에서 왔으므로 그대로 따른다.
        crate::commands::startup::migrate_legacy_startup_mode();
        // 차단 의도: 트레이 상주는 영속값을 따른다 (로그인 자동 시작·업데이트
        // 후 재실행·더블클릭이 같은 의도로 시작한다). 콘솔 실행은 CLI 그대로.
        let persisted = qt6_app::settings::AppSettings::load(&paths.settings_file).blocking_enabled;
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
            None if tray_mode => match wait_for_target(tray.as_ref(), &paths) {
                Some(p) => p,
                None => {
                    println!("watch: stopped while waiting for KakaoTalkUI.exe");
                    // `exit`는 Drop을 건너뛰므로 트레이 아이콘을 먼저 지운다.
                    drop(tray);
                    std::process::exit(0);
                }
            },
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
        }
        // 미검증 빌드: 콘솔은 변경 없이 종료(3), 상주는 관찰만 하며 남는다
        // (카카오톡 자체 업데이트 뒤 로그인마다 조용히 사라지지 않게).
        let mut suspended = false;
        if apply_mode && !crate::runtime::verify_current_build(profile, pid) {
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
        let hook_join = std::thread::spawn(move || qt6_win32::spawn_hook_thread(pid, 256, stop_rx));
        unsafe {
            let _ = windows::Win32::System::Console::SetConsoleCtrlHandler(
                Some(crate::runtime::watch_ctrl_handler),
                true,
            );
        }
        // 데스크톱 바인딩은 트레이 창 생성 전(begin 초반)으로 이동했다.
        let mut engine = Engine::new();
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
        }
        let reflow = qt6_app::reflow::ReflowRuntime::default();
        engine.load_journal(&paths.journal_file);
        let start = qt6_win32::process_start_time(pid).unwrap_or(0);

        // 위에서 미리 기동한 후크 설치에 합류한다 (COM MTA + 메시지 펌프).
        // 설치 실패 시 주기 재평가 폴백으로 동작한다.
        let hook_events = hook_join.join().unwrap_or(None);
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
                if suspended {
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
            last_status: String::from("감시 시작"),
            last_tooltip: String::new(),
            layout_error: None,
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

    /// 레이아웃 헬퍼에 복원을 요청하고 기다린다. 대기(최대 15초) 동안에도
    /// 트레이 메시지를 펌프해 메뉴·아이콘이 멈추지 않게 한다.
    #[cfg(windows)]
    pub fn stop_reflow(&mut self) -> Result<(), String> {
        let tray = &self.tray;
        self.reflow.stop_with(|| {
            if let Some((t, _)) = tray {
                t.pump();
            }
        })
    }

    /// 로그인 직후 탐색기가 늦게 뜨면 트레이 설치가 실패한다. 실패를
    /// 확정하지 않고 셸이 준비되는 대로 다시 등록해 "실행 중인데 아이콘이
    /// 없음" 상태를 없앤다. 성공·불필요 시 재시도를 멈춘다.
    #[cfg(windows)]
    pub fn retry_tray_install_if_due(&mut self) {
        if !tray_retry_due(self.next_tray_retry, Instant::now()) {
            return;
        }
        self.next_tray_retry = Some(Instant::now() + Duration::from_secs(60));
        if !self.tray_mode || self.tray.is_some() {
            self.next_tray_retry = None;
            return;
        }
        if !qt6_win32::tray::shell::shell_tray_present() {
            return;
        }
        match qt6_win32::TrayHandle::install("카카오톡 Qt6 광고 차단기") {
            Ok((handle, rx)) => {
                qt6_win32::set_end_session_handler(on_end_session);
                handle.notify(
                    "카카오톡 Qt6 광고 차단기",
                    "백그라운드에서 광고를 감시·차단합니다",
                );
                self.tray = Some((handle, rx));
                self.next_tray_retry = None;
                qt6_app::log::log_event(
                    &self.paths.log_file,
                    "tray installed late (shell became ready)",
                );
            }
            Err(error) => {
                qt6_app::log::log_event(
                    &self.paths.log_file,
                    &format!("tray late install failed: {error}"),
                );
            }
        }
    }

    /// 주기적 드리프트 검사. 불일치 시 observe-only로 고정하고,
    /// 일시적 실패는 연속 3회 성공 시 해제한다 (영구 고착 방지).
    #[cfg(windows)]
    pub fn check_drift(&mut self) {
        if self.last_drift_check.elapsed().as_secs() < 30 {
            return;
        }
        self.last_drift_check = Instant::now();
        // 평소에는 가벼운 변경 감지로 1초대 차단을 피한다. 실패 의심 시에만
        // 전체 검증(서명 포함)으로 확정한다 (일시 읽기 오류 오판 방지).
        let verified = if crate::runtime::quick_verify_build(&self.profile, self.pid) {
            true
        } else {
            crate::runtime::verify_current_build(&self.profile, self.pid)
        };
        let (next_suspended, next_streak) =
            crate::runtime::next_suspend_state(self.suspended, self.suspend_streak, verified);
        if next_suspended && !self.suspended {
            let _ = self.stop_reflow();
            println!("watch: build drift detected — suspending mutations");
        }
        if !next_suspended && self.suspended {
            println!("watch: build re-verified (3 consecutive passes) — resuming");
        }
        self.suspended = next_suspended;
        self.suspend_streak = next_streak;
    }

    /// PID 재확인: 프로세스 재시작 시 타깃을 다시 찾는다.
    /// 반환 `true`면 타깃이 사라져 루프를 종료해야 한다.
    #[cfg(windows)]
    pub fn refresh_target_on_restart(&mut self) -> bool {
        use crossbeam_channel::bounded;

        let cur_start = qt6_win32::process_start_time(self.pid).unwrap_or(0);
        if cur_start != 0 && (self.start == 0 || cur_start == self.start) {
            return false;
        }
        let found = match crate::runtime::discover_target_pid() {
            Some(p) => Some(p),
            // 상주 모드: 종료가 아니라 복원 후 다음 카카오톡을 기다린다.
            None if self.tray_mode => {
                println!("watch: target exited; restoring and waiting for KakaoTalkUI.exe");
                self.release_target();
                wait_for_target(self.tray.as_ref(), &self.paths)
            }
            None => None,
        };
        match found {
            Some(p) => {
                if p != self.pid {
                    println!(
                        "watch: target restarted (old pid={} new pid={p}); re-identifying",
                        self.pid
                    );
                    // 구 후크는 죽은 pid에 묶여 있으므로 스레드를 멈추고
                    // 새 pid에 다시 건다. 실패하면 주기 재평가 폴백.
                    let _ = self.stop_tx.try_send(());
                    let (new_stop_tx, new_stop_rx) = bounded::<()>(1);
                    self.stop_tx = new_stop_tx;
                    self.hook_events = qt6_win32::spawn_hook_thread(p, 256, new_stop_rx);
                    if self.hook_events.is_none() {
                        println!(
                            "warning: WinEventHook unavailable; falling back to periodic polling"
                        );
                    }
                    self.pid = p;
                }
                self.start = qt6_win32::process_start_time(self.pid).unwrap_or(0);
                // 구세대 저널 정리: 현 세대가 복원할 수 없는 항목은
                // NotOwned로 종료하고 보고는 teardown에 합친다.
                let retired = self
                    .engine
                    .journal
                    .retire_stale_generations(self.pid, self.start);
                if !retired.is_empty() {
                    println!(
                        "watch: retired {} stale journal entries from previous generation",
                        retired.len()
                    );
                    self.retired.extend(retired);
                }
                let _ = self.stop_reflow();
                // 새 세대는 실패 이력 없이 시작한다 (사용자 의도는 유지).
                self.reflow_retry.reset();
                self.engine.reset_respawn_circuit();
                self.layout_error = None;
                self.suspended = !crate::runtime::verify_current_build(&self.profile, self.pid);
                self.suspend_streak = 0;
                self.last_drift_check = Instant::now();
                false
            }
            None => {
                println!("watch: target exited; restoring and stopping");
                true
            }
        }
    }

    /// 타깃이 사라졌을 때: 레이아웃 헬퍼를 정리하고 죽은 세대의 저널을
    /// 닫은 뒤 대기 상태를 표시한다.
    #[cfg(windows)]
    fn release_target(&mut self) {
        let _ = self.stop_reflow();
        if let Some(live) = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE) {
            let pruned = self.engine.journal.prune_dead_entries(0, &live);
            if !pruned.is_empty() {
                self.retired.extend(pruned);
                let _ = self.engine.save_journal(&self.paths.journal_file);
            }
        }
        self.confirmed_last = 0;
        self.last_status = WAITING_STATUS.to_string();
        super::round::sync_tooltip(self);
        if let Some((t, _)) = &self.tray {
            t.notify(
                "카카오톡 Qt6 광고 차단기",
                "카카오톡이 종료됨: 다시 실행되면 이어서 차단합니다",
            );
        }
    }
}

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

/// 대기 중 타깃 재탐색 간격.
pub const TARGET_PROBE_INTERVAL: Duration = Duration::from_secs(1);

/// 타깃 대기의 순수 핵심: `discover`가 PID를 내놓거나 `stop`이 참이 될
/// 때까지 `idle`로 쉬며 반복한다. 중지면 `None`.
/// 트레이 재시도 시점이 됐는가 (단위 테스트용 순수 판정).
pub fn tray_retry_due(next: Option<Instant>, now: Instant) -> bool {
    next.is_some_and(|at| now >= at)
}

pub fn wait_for_target_with(
    mut discover: impl FnMut() -> Option<u32>,
    mut stop: impl FnMut() -> bool,
    mut idle: impl FnMut(),
) -> Option<u32> {
    loop {
        if stop() {
            return None;
        }
        if let Some(pid) = discover() {
            return Some(pid);
        }
        idle();
    }
}

/// 카카오톡이 실행될 때까지 트레이를 살려 둔 채 기다린다.
/// 트레이 종료·`--stop`·Ctrl+C면 `None`.
#[cfg(windows)]
pub fn wait_for_target(
    tray: Option<&(qt6_win32::TrayHandle, Receiver<qt6_win32::TrayCommand>)>,
    paths: &qt6_app::config::RuntimePaths,
) -> Option<u32> {
    use std::sync::atomic::Ordering;

    println!("watch: waiting for KakaoTalkUI.exe");
    qt6_app::log::log_event(&paths.log_file, "watch waiting for target");
    if let Some((t, _)) = tray {
        t.set_tooltip(&format!("카카오톡 Qt6 광고 차단기\n{WAITING_STATUS}"));
    }
    let mut last_probe: Option<Instant> = None;
    wait_for_target_with(
        || {
            if last_probe.is_some_and(|at| at.elapsed() < TARGET_PROBE_INTERVAL) {
                return None;
            }
            last_probe = Some(Instant::now());
            crate::runtime::discover_target_pid()
        },
        || {
            crate::runtime::WATCH_STOP.load(Ordering::SeqCst)
                || qt6_win32::quit_requested()
                || std::fs::remove_file(paths.watch_stop_request()).is_ok()
        },
        || {
            if let Some((t, rx)) = tray {
                t.pump();
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        // 종료는 `quit_requested`가 처리한다.
                        qt6_win32::TrayCommand::Quit => {}
                        qt6_win32::TrayCommand::ShowStatus => {
                            t.notify("카카오톡 Qt6 광고 차단기", WAITING_STATUS)
                        }
                        _ => t.notify(
                            "카카오톡 Qt6 광고 차단기",
                            "카카오톡이 실행되면 사용할 수 있습니다",
                        ),
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        },
    )
}

/// 로그오프·시스템 종료: 이 처리에서 돌아가면 OS가 프로세스를 끝내므로,
/// 적용 중인 레이아웃 헬퍼에 복원을 요청하고 짧게 기다린다. 다음 로그인에
/// "비정상 종료" 잔재로 남지 않게 한다.
#[cfg(windows)]
fn on_end_session() {
    let paths = qt6_app::config::runtime_paths();
    // 상태가 APPLIED면 헬퍼가 정리를 유지 중이다 (이 시점 기준의 "미복원").
    if qt6_app::reflow::detect_unclean_shutdown(&paths.appdata_dir).is_some() {
        qt6_app::reflow::nudge_stale_helper_to_restore(&paths.appdata_dir, Duration::from_secs(4));
    }
    qt6_app::log::log_event(&paths.log_file, "session ending: layout restore requested");
}

#[cfg(test)]
mod tests {
    use super::{resolve_apply_mode, tray_retry_due, wait_for_target_with};

    #[test]
    fn tray_sessions_follow_the_persisted_intent() {
        // 트레이: 영속 의도가 꺼져 있으면 기본 실행도 관찰로 시작한다.
        assert!(resolve_apply_mode(true, true, true));
        assert!(!resolve_apply_mode(true, true, false));
        // `--shadow`는 의도와 무관하게 관찰만 한다.
        assert!(!resolve_apply_mode(false, true, true));
        // 콘솔 실행은 명시한 CLI 그대로다.
        assert!(resolve_apply_mode(true, false, false));
        assert!(!resolve_apply_mode(false, false, true));
    }

    #[test]
    fn tray_retry_fires_once_due_then_reschedules() {
        use std::time::Duration;
        let now = std::time::Instant::now();
        assert!(!tray_retry_due(None, now));
        assert!(!tray_retry_due(Some(now + Duration::from_secs(60)), now));
        assert!(tray_retry_due(Some(now), now));
        assert!(tray_retry_due(
            Some(now.checked_sub(Duration::from_secs(1)).unwrap_or(now)),
            now
        ));
    }

    #[test]
    fn waits_until_target_appears() {
        let mut probes = 0;
        let mut idles = 0;
        let pid = wait_for_target_with(
            || {
                probes += 1;
                (probes == 4).then_some(5708)
            },
            || false,
            || idles += 1,
        );
        assert_eq!(pid, Some(5708));
        assert_eq!(idles, 3, "idles between the empty probes only");
    }

    #[test]
    fn stop_request_ends_wait_without_target() {
        let mut checks = 0;
        let pid = wait_for_target_with(
            || None,
            || {
                checks += 1;
                checks > 2
            },
            || {},
        );
        assert_eq!(pid, None);
    }
}
