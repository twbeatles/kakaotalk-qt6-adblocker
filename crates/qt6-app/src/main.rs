#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! CLI 진입점: 기본 상주 광고 영역 정리, `--shadow`는 명시적 관찰 전용.
//!
//! 릴리스 빌드는 GUI 서브시스템이다: 콘솔에서 실행하면 부모 콘솔에 붙어
//! 기존처럼 입출력하고, 더블클릭·시작프로그램처럼 콘솔 없이 실행하면
//! 트레이 상주 감시로 진입한다 (콘솔 플래시 후 종료되지 않는다).
//!
//! 종료 코드: 0=정상, 2=지원 외 OS, 3=미검증 빌드, 4=관찰 오류,
//! 5=복원 실패, 6=권한·타깃 검증 실패.

use std::path::PathBuf;

use clap::Parser;
use qt6_app::{config, update};
use qt6_core::LayoutProfile;

#[derive(Debug, Parser)]
#[command(
    name = "kakaotalk-qt6-adblocker",
    version,
    about = "KakaoTalk Qt6 하단 광고 영역 정리 (기본: 레이아웃 확장 + 상주)"
)]
struct Cli {
    /// 환경·프로세스·프로파일 준비 상태 보고.
    #[arg(long)]
    self_check: bool,

    /// JSON 출력 (self-check/dump-tree/shadow와 조합).
    #[arg(long)]
    json: bool,

    /// 타깃 버전·PID·서명 요약 출력 (민감정보 무기록).
    #[arg(long)]
    inspect: bool,

    /// 창 트리를 JSON으로 덤프.
    #[arg(long)]
    dump_tree: bool,

    /// 덤프 시 제목 마스킹 (기본 켜짐).
    #[arg(long, default_value_t = true)]
    redact: bool,

    /// 관찰만 수행하고 변경 0건. 내부 Qt 실행기를 시작하지 않는다.
    #[arg(long, conflicts_with = "apply")]
    shadow: bool,

    /// 검증된 독립 광고 HWND만 SW_HIDE로 은닉.
    #[arg(long)]
    apply: bool,

    /// 서명된 업데이트가 있는지 확인만 한다 (다운로드 없음).
    #[arg(long)]
    check_update: bool,

    /// 서명된 업데이트를 다운로드·스테이징 후 헬퍼에 인계하고 종료한다.
    #[arg(long)]
    update: bool,

    /// 상주 모드: 이벤트 기반 관찰/적용 루프 (Ctrl+C로 종료 시 복원).
    /// `--apply`와 함께 주면 검증된 광고만 지속적으로 은닉한다.
    #[arg(long)]
    watch: bool,

    /// 트레이 상주 감시. 콘솔에서 줘도 콘솔을 떼고 상주한다.
    /// 메뉴: 상태 보기 / 지금 광고 적용 / 숨긴 창 복원 / 복원 후 종료.
    /// 콘솔 없이 실행(더블클릭·시작프로그램)하면 모드 미지정 시 자동 상주한다.
    #[arg(long)]
    tray: bool,

    /// 내부 Qt 레이아웃 정리를 끄고 기존 외부 광고 창 숨김만 사용.
    #[arg(long)]
    no_reflow: bool,

    /// 실행 중인 상주 차단기를 중지하고 레이아웃·광고 창을 복원한다.
    #[arg(long)]
    stop: bool,

    /// 로그인 시 상주 관찰(`--watch` 섀도우) 자동 시작 등록.
    #[arg(long)]
    register_startup: bool,

    /// 시작프로그램 등록 해제.
    #[arg(long)]
    unregister_startup: bool,

    /// 시작프로그램 등록 상태 확인.
    #[arg(long)]
    startup_status: bool,

    /// 덤프·섀도우에서 제목 마스킹 비활성화 (로컬 진단용).
    #[arg(long)]
    no_redact: bool,

    /// 숨긴 창을 SW_SHOWNA로 복원 후 계속 실행(단발 실행에서는 복원 후 종료).
    #[arg(long)]
    off: bool,

    /// 저널 복원 후 종료.
    #[arg(long)]
    restore_and_exit: bool,

    /// 사용자 지정 프로파일 경로 (생략하면 EXE에 포함된 검증 프로파일 사용).
    #[arg(long)]
    profile: Option<PathBuf>,

    /// 관찰 반복 횟수 (`--shadow` 전용).
    #[arg(long, default_value_t = 1)]
    rounds: u32,

    /// 라운드 간 대기 ms (`--shadow` 전용) / `--watch` 주기 재평가 간격 하한.
    #[arg(long, default_value_t = 500)]
    interval_ms: u64,
}

fn exit_code_for(code: i32) -> ! {
    std::process::exit(code);
}

fn load_profile(path: Option<&std::path::Path>) -> Result<LayoutProfile, String> {
    // 로그인 자동 시작·바로가기·단독 EXE 실행의 작업 디렉터리는 저장소가 아니다.
    // 기본 프로파일은 빌드에 고정하고, 명시된 파일 오류는 대체 없이 보고한다.
    let text = match path {
        Some(path) => {
            std::fs::read_to_string(path).map_err(|e| format!("profile read failed: {e}"))?
        }
        None => include_str!("../../../profiles/beta-26.9.2.447.json").to_string(),
    };
    LayoutProfile::parse_json(&text).map_err(|e| format!("profile invalid: {e}"))
}

fn main() {
    // 셀프 업데이트 교체 직후 헬퍼의 준비 handshake에 응답한다.
    // 평소 실행에는 환경변수가 없으므로 즉시 false로 복귀한다.
    // 응답에는 3초 체류가 포함된다 (헬퍼의 250ms 생존 확인용).
    let _ = qt6_updater::signal_update_readiness_if_requested();
    let mut cli = Cli::parse();
    normalize_default_mode(&mut cli);

    if cli.stop {
        let paths = config::runtime_paths();
        if let Err(error) = std::fs::create_dir_all(&paths.appdata_dir).and_then(|_| {
            std::fs::write(
                paths.appdata_dir.join("watch-stop.request"),
                b"stop-and-restore",
            )
        }) {
            eprintln!("stop request failed: {error}");
            exit_code_for(5);
        }
        return;
    }

    if cli.self_check {
        run_self_check(&cli);
        return;
    }

    if cli.register_startup || cli.unregister_startup || cli.startup_status {
        run_startup(&cli);
        return;
    }

    if cli.check_update {
        run_check_update(&cli);
        return;
    }

    if cli.update {
        run_update(&cli);
        return;
    }

    let profile = match load_profile(cli.profile.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            exit_code_for(4);
        }
    };

    #[cfg(windows)]
    {
        // 콘솔 없는 GUI 실행(더블클릭·시작프로그램)은 출력할 곳이 없으므로
        // 1회성 shadow로 플래시 종료하지 않고 트레이 상주 감시로 진입한다.
        if should_enter_tray(ensure_console(), &cli) {
            run_watch(&profile, &cli);
            return;
        }
    }

    if cli.inspect {
        run_inspect(&profile, &cli);
        return;
    }

    if cli.dump_tree {
        run_dump_tree(&profile, &cli);
        return;
    }

    if cli.restore_and_exit || cli.off {
        // 저널 읽기·쓰기 직렬화: 상주 --watch·--apply와 동시에 실행되면
        // 저널이 last-writer-wins로 유실되므로 단일 인스턴스로 막는다.
        // --watch 실행 중이면 먼저 종료해야 한다 (종료 시 자체 복원 수행).
        guard_single_instance();
        run_restore(&profile, &cli, cli.restore_and_exit);
        return;
    }

    if cli.shadow && !cli.watch && !cli.tray {
        run_shadow(&profile, &cli);
        return;
    }

    if cli.watch {
        run_watch(&profile, &cli);
        return;
    }

    if cli.apply {
        guard_single_instance();
        run_apply(&profile, &cli);
        return;
    }

    // 명시적 진단 옵션만 있는 경우의 관찰 폴백.
    run_shadow(&profile, &cli);
}

fn run_self_check(cli: &Cli) {
    let os = std::env::consts::OS;
    let desktop = qt6_win32::ensure_default_desktop()
        .map(|_| "ok")
        .unwrap_or("unavailable");
    #[cfg(windows)]
    let targets = qt6_win32::find_pids_by_name("KakaoTalkUI.exe").len();
    #[cfg(not(windows))]
    let targets = 0usize;
    #[cfg(windows)]
    let reflow_bundled = qt6_app::reflow::bundled_helper_available();
    #[cfg(not(windows))]
    let reflow_bundled = false;
    let profile_status = load_profile(cli.profile.as_deref())
        .map(|p| format!("ok({})", p.profile_id))
        .unwrap_or_else(|e| e);
    let update_channel = if config::UPDATE_PUBLIC_KEY_B64.is_empty() {
        "unconfigured (signing key not issued)".to_string()
    } else {
        update::MANIFEST_URL.to_string()
    };

    if cli.json {
        println!(
            "{}",
            serde_json::json!({
                "os": os,
                "desktop_binding": desktop,
                "target_processes": targets,
                "profile": profile_status,
                "app_version": config::VERSION,
                "update_channel": update_channel,
                "rea": "NOT_RUN",
                "mode": "layout-default",
                "reflow_bundled": reflow_bundled,
            })
        );
    } else {
        println!("os: {os}");
        println!("app_version: {}", config::VERSION);
        println!("desktop_binding: {desktop}");
        println!("target_processes(KakaoTalkUI.exe): {targets}");
        println!("profile: {profile_status}");
        println!("update_channel: {update_channel}");
        println!("rea: NOT_RUN (runtime observation only)");
        println!("default_mode: layout-reflow; bundled_runtime: {reflow_bundled}");
    }
}

/// 변경 동작 전 단일 인스턴스 확보. 이미 실행 중이면 종료 코드 6.
fn guard_single_instance() {
    #[cfg(windows)]
    {
        match qt6_win32::InstanceMutex::acquire() {
            Ok(_guard) => {
                // 프로세스 종료까지 유지해야 하므로 의도적으로 해제하지 않는다.
                std::mem::forget(_guard);
            }
            Err(_) => {
                eprintln!("error: another instance is already running");
                exit_code_for(6);
            }
        }
    }
}

fn run_check_update(cli: &Cli) {
    match update::check_for_update() {
        Ok(manifest) => {
            if cli.json {
                println!(
                    "{}",
                    serde_json::json!({
                        "update_available": true,
                        "version": manifest.version,
                        "tag": manifest.tag,
                        "artifact_url": manifest.artifact_url,
                        "sha256": manifest.sha256,
                        "size": manifest.size,
                    })
                );
            } else {
                println!("update available: {} ({})", manifest.version, manifest.tag);
                println!("artifact: {}", manifest.artifact_url);
            }
        }
        Err(update::UpdateError::NoUpdate) => {
            if cli.json {
                println!(
                    "{}",
                    serde_json::json!({"update_available": false, "version": config::VERSION})
                );
            } else {
                println!("already on the latest version ({})", config::VERSION);
            }
        }
        Err(err) => {
            eprintln!("error: update check failed: {err}");
            exit_code_for(4);
        }
    }
}

fn run_update(cli: &Cli) {
    guard_single_instance();
    if !update::try_begin_update() {
        eprintln!("error: another update is already in progress");
        exit_code_for(6);
    }
    let result = (|| {
        let manifest = update::check_for_update()?;
        if cli.json {
            println!(
                "{}",
                serde_json::json!({
                    "update_available": true,
                    "version": manifest.version,
                    "staging": true,
                })
            );
        } else {
            println!("update found: {}, downloading...", manifest.version);
        }
        update::apply_update(&manifest)?;
        Ok::<_, update::UpdateError>(manifest.version)
    })();
    update::end_update();
    match result {
        Ok(version) => {
            // 헬퍼가 교체하려면 이 프로세스가 종료돼야 한다.
            qt6_app::log::log_event(
                &config::runtime_paths().log_file,
                &format!("update staged {version}"),
            );
            println!("staged update {version}; exiting so the helper can swap binaries.");
            std::process::exit(0);
        }
        Err(update::UpdateError::NoUpdate) => {
            println!("already on the latest version ({})", config::VERSION);
        }
        Err(err) => {
            eprintln!("error: update failed: {err}");
            exit_code_for(4);
        }
    }
}

#[cfg(windows)]
static WATCH_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
unsafe extern "system" fn watch_ctrl_handler(_event: u32) -> windows::core::BOOL {
    WATCH_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
    windows::core::BOOL(1)
}

/// 상주 모드: WinEventHook 이벤트 + 주기 재평가 + 드리프트 중단.
fn run_watch(profile: &LayoutProfile, cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = (profile, cli);
        eprintln!("error: watch requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use crossbeam_channel::bounded;
        use qt6_engine::Engine;
        use qt6_win32::RealWin32;

        guard_single_instance();
        let _config_guard = match qt6_win32::ConfigMutex::acquire() {
            Ok(g) => g,
            Err(_) => {
                eprintln!("error: configuration is busy (another instance holds it)");
                exit_code_for(6);
            }
        };
        let mut apply_mode = cli.apply;
        // 트레이 모드: `--tray` 강제, 또는 콘솔 없는 실행(더블클릭·로그인).
        let mut has_console = ensure_console();
        if cli.tray && has_console {
            // 상주 시작: 콘솔을 떼어 터미널 프롬프트에 복귀시킨다.
            unsafe {
                let _ = windows::Win32::System::Console::FreeConsole();
            }
            has_console = false;
        }
        let tray_mode = cli.tray || !has_console;
        let _ = has_console;
        let mut pid = match discover_target_pid() {
            Some(p) => p,
            None => {
                eprintln!("error: KakaoTalkUI.exe not running");
                exit_code_for(6);
            }
        };
        if apply_mode && !verify_current_build(profile, pid) {
            eprintln!("error: unverified build (hash/signature/path mismatch) — no touch");
            exit_code_for(3);
        }
        unsafe {
            let _ = windows::Win32::System::Console::SetConsoleCtrlHandler(
                Some(watch_ctrl_handler),
                true,
            );
        }
        let _ = qt6_win32::ensure_default_desktop();
        let mut engine = Engine::new();
        engine.profile_rule = Some(profile.rules.bottom_banner.clone());
        engine.profile_allows_mutation = profile.allow_mutation;
        let paths = config::runtime_paths();
        let mut reflow = qt6_app::reflow::ReflowRuntime::default();
        let watch_stop = paths.appdata_dir.join("watch-stop.request");
        let _ = std::fs::remove_file(&watch_stop);
        engine.load_journal(&paths.journal_file);
        let mut start = qt6_win32::process_start_time(pid).unwrap_or(0);

        // 후크 전용 스레드 (COM MTA + 메시지 펌프). 설치 실패 시
        // 주기 재평가 폴백으로 동작한다.
        let (mut stop_tx, stop_rx) = bounded::<()>(1);
        let mut hook_events = qt6_win32::spawn_hook_thread(pid, 256, stop_rx);
        if hook_events.is_none() {
            eprintln!("warning: WinEventHook unavailable; falling back to periodic polling");
        }

        let tick_ms = cli.interval_ms.max(1000);
        let mut last_full = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(3600))
            .unwrap_or_else(std::time::Instant::now);
        let mut last_drift_check = std::time::Instant::now();
        let mut suspended = false;
        let mut suspend_streak = 0u32;
        let mut rounds: u64 = 0;
        let mut last_status = String::from("감시 시작");
        let mut last_tooltip = String::new();
        let mut layout_error: Option<String> = None;

        // 트레이 아이콘 등록 (실패하면 헤드리스로 계속).
        let tray: Option<(
            qt6_win32::TrayHandle,
            crossbeam_channel::Receiver<qt6_win32::TrayCommand>,
        )> = if tray_mode {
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
        if let Some((t, _)) = &tray {
            t.notify(
                "카카오톡 Qt6 광고 차단기",
                if apply_mode {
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
        loop {
            if WATCH_STOP.load(std::sync::atomic::Ordering::SeqCst)
                || std::fs::remove_file(&watch_stop).is_ok()
            {
                break;
            }
            // 트레이 메시지 펌프 + 메뉴 명령 처리 (등록 스레드와 동일).
            let mut menu_apply = false;
            let mut menu_restore = false;
            if let Some((t, rx)) = &tray {
                t.pump();
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        qt6_win32::TrayCommand::ApplyOnce => menu_apply = true,
                        qt6_win32::TrayCommand::RestoreNow => menu_restore = true,
                        qt6_win32::TrayCommand::ShowStatus => {
                            t.notify("카카오톡 Qt6 광고 차단기", &last_status);
                        }
                        qt6_win32::TrayCommand::Quit => {
                            WATCH_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
                        }
                    }
                }
            }
            // 이벤트 대기 (디바운스) — 타임아웃이면 주기 재평가로 폴백.
            let got_event = hook_events
                .as_ref()
                .map(|rx| {
                    // 몰려든 이벤트를 비우고 최신 힌트만 남긴다.
                    let mut any = false;
                    while rx.try_recv().is_ok() {
                        any = true;
                    }
                    any
                })
                .unwrap_or(false)
                || hook_events.as_ref().is_some_and(|rx| {
                    rx.recv_timeout(std::time::Duration::from_millis(200))
                        .is_ok()
                });
            let due_full = last_full.elapsed().as_millis() as u64 >= tick_ms;
            if !got_event && !due_full {
                continue;
            }
            // 디바운스: 몰려든 이벤트를 한 번의 스냅샷으로 합친다.
            std::thread::sleep(std::time::Duration::from_millis(
                qt6_engine::DEBOUNCE_MS.min(tick_ms),
            ));
            // PID 재확인: 프로세스 재시작 시 타깃을 다시 찾는다.
            let cur_start = qt6_win32::process_start_time(pid).unwrap_or(0);
            if cur_start == 0 || (start != 0 && cur_start != start) {
                match discover_target_pid() {
                    Some(p) => {
                        if p != pid {
                            println!(
                                "watch: target restarted (old pid={pid} new pid={p}); re-identifying"
                            );
                            // 구 후크는 죽은 pid에 묶여 있으므로 스레드를 멈추고
                            // 새 pid에 다시 건다. 실패하면 주기 재평가 폴백.
                            let _ = stop_tx.try_send(());
                            let (new_stop_tx, new_stop_rx) = bounded::<()>(1);
                            stop_tx = new_stop_tx;
                            hook_events = qt6_win32::spawn_hook_thread(p, 256, new_stop_rx);
                            if hook_events.is_none() {
                                println!("warning: WinEventHook unavailable; falling back to periodic polling");
                            }
                            pid = p;
                        }
                        start = qt6_win32::process_start_time(pid).unwrap_or(0);
                        let _ = reflow.stop();
                        suspended = !verify_current_build(profile, pid);
                        suspend_streak = 0;
                        last_drift_check = std::time::Instant::now();
                    }
                    None => {
                        println!("watch: target exited; restoring and stopping");
                        break;
                    }
                }
            }
            // I10: 주기적 드리프트 검사. 불일치 시 observe-only로 고정.
            // 일시적 실패는 연속 3회 성공 시 해제한다 (영구 고착 방지).
            if last_drift_check.elapsed().as_secs() >= 30 {
                last_drift_check = std::time::Instant::now();
                let verified = verify_current_build(profile, pid);
                let (next_suspended, next_streak) =
                    next_suspend_state(suspended, suspend_streak, verified);
                if next_suspended && !suspended {
                    let _ = reflow.stop();
                    println!("watch: build drift detected — suspending mutations");
                }
                if !next_suspended && suspended {
                    println!("watch: build re-verified (3 consecutive passes) — resuming");
                }
                suspended = next_suspended;
                suspend_streak = next_streak;
            }
            // 트레이 메뉴: 수동 복원.
            if menu_restore {
                apply_mode = false;
                layout_error = reflow.stop().err();
                let mut backend = RealWin32::new();
                let recs = engine.restore(&mut backend, pid, start);
                let _ = engine.save_journal(&paths.journal_file);
                let okc = recs
                    .iter()
                    .filter(|r| r.status == qt6_engine::RestoreStatus::Restored)
                    .count();
                last_status = layout_error
                    .clone()
                    .unwrap_or_else(|| format!("차단 중지 · 레이아웃 및 {okc}개 창 복원"));
                if let Some((t, _)) = &tray {
                    t.notify("카카오톡 Qt6 광고 차단기", &last_status);
                }
            }
            // 트레이 메뉴: 1회 적용 (명시적 승인 — 검증·게이트는 그대로).
            let mut do_apply = apply_mode && !suspended;
            let mut menu_round = false;
            if menu_apply {
                if suspended {
                    last_status = "검증 대기 중: 적용 보류".to_string();
                    if let Some((t, _)) = &tray {
                        t.notify("카카오톡 Qt6 광고 차단기", &last_status);
                    }
                } else if !verify_current_build(profile, pid) {
                    last_status = "빌드 검증 실패: 적용 보류".to_string();
                    if let Some((t, _)) = &tray {
                        t.notify("카카오톡 Qt6 광고 차단기", &last_status);
                    }
                    suspended = true;
                    suspend_streak = 0;
                } else {
                    apply_mode = true;
                    layout_error = None;
                    do_apply = true;
                    menu_round = true;
                }
            }
            rounds += 1;
            last_full = std::time::Instant::now();
            if do_apply && !cli.no_reflow {
                let conflicts = qt6_win32::find_conflicting_mutators(std::process::id());
                let result = if conflicts.is_empty() {
                    reflow.ensure_running(pid, start, &paths.appdata_dir)
                } else {
                    Err("다른 광고 차단기가 실행 중이므로 레이아웃 변경 중지".to_string())
                };
                match result {
                    Ok(()) => last_status = "하단 광고 영역 제거 · 채팅 목록 확장 중".to_string(),
                    Err(error) => {
                        let _ = reflow.stop();
                        apply_mode = false;
                        last_status = format!("레이아웃 정리 중단: {error}");
                        layout_error = Some(last_status.clone());
                        qt6_app::log::log_event(&paths.log_file, &last_status);
                        if let Some((t, _)) = &tray {
                            t.notify("레이아웃 정리 실패", &last_status);
                        }
                    }
                }
                if menu_round {
                    if let Some((t, _)) = &tray {
                        t.notify("카카오톡 Qt6 광고 차단기", &last_status);
                    }
                }
            } else if do_apply {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let probe = RealWin32::new();
                engine.detect_respawns(&probe, pid, start, now_ms);
                if engine.respawn_circuit_open {
                    println!("watch: respawn circuit open — mutations suspended");
                    suspended = true;
                    let _ = engine.save_journal(&paths.journal_file);
                    continue;
                }
                let conflicts = qt6_win32::find_conflicting_mutators(std::process::id());
                engine.conflicting_mutator = !conflicts.is_empty();
                let mut backend = RealWin32::new();
                let outcome = engine.apply(&mut backend, pid, start, true);
                if outcome.mutations > 0 {
                    let _ = engine.save_journal(&paths.journal_file);
                    println!(
                        "watch round {rounds}: hidden={:?} denied={:?}",
                        outcome.hidden, outcome.denied
                    );
                }
                last_status = format!("차단 중 · 이번 라운드 숨김 {}건", outcome.hidden.len());
                if menu_round && tray.is_some() {
                    // 메뉴에서 시작한 라운드: 결과를 풍선으로 피드백한다.
                    if let Some((t, _)) = &tray {
                        t.notify("카카오톡 Qt6 광고 차단기", &last_status);
                    }
                }
            } else {
                let backend = RealWin32::new();
                let rows = engine.shadow(&backend, pid, !suspended);
                let confirmed = rows.iter().filter(|r| r.decision == "CONFIRMED_AD").count();
                if confirmed > 0 || rounds.is_multiple_of(12) {
                    println!("watch round {rounds}: confirmed_ads={confirmed} mutations=0");
                }
                last_status = layout_error
                    .clone()
                    .unwrap_or_else(|| format!("관찰 중 · 광고 {confirmed}건 · 변경 0건"));
            }
            if let Some((t, _)) = &tray {
                let tip = format!("카카오톡 Qt6 광고 차단기\n{last_status}");
                if tip != last_tooltip {
                    last_tooltip = tip.clone();
                    t.set_tooltip(&tip);
                }
            }
            let _ = got_event;
        }

        let _ = stop_tx.try_send(());
        let layout_restore_failed = reflow.stop().is_err();
        // 종료 시 복원 (R07: 소유분만). 죽은 소유자 항목은 먼저 정리한다.
        let mut backend = RealWin32::new();
        let mut records = match qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE) {
            Some(live) => engine.journal.prune_dead_entries(pid, &live),
            None => Vec::new(),
        };
        records.extend(engine.restore(&mut backend, pid, start));
        let _ = engine.save_journal(&paths.journal_file);
        let failed = records
            .iter()
            .filter(|r| r.status == qt6_engine::RestoreStatus::Failed)
            .count();
        if let Some((t, _)) = &tray {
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
            "watch: stopped after {rounds} rounds; restored {} window(s)",
            records.len()
        );
        std::process::exit(if failed > 0 || layout_restore_failed {
            5
        } else {
            0
        });
    }
}

/// 드리프트 중단 상태 전이 (테스트 가능 순수 함수).
///
/// 검증 실패 1회로 즉시 중단하고, 중단 중 연속 3회 성공해야 해제한다.
/// 일시적 읽기 실패(카카오톡 자체 업데이트 순간 등)가 세션 내내 달라붙지
/// 않으면서, 실제 드리프트에서는 보수적으로 유지된다.
fn next_suspend_state(suspended: bool, streak: u32, verified: bool) -> (bool, u32) {
    if !verified {
        return (true, 0);
    }
    if !suspended {
        return (false, 0);
    }
    let streak = streak.saturating_add(1);
    if streak >= 3 {
        (false, 0)
    } else {
        (true, streak)
    }
}

/// 사용 가능한 콘솔을 확보한다. GUI 서브시스템 릴리스 바이너리도
/// 터미널에서 실행하면 부모 콘솔에 붙어 기존처럼 입출력한다.
/// 반환값: 출력 가능한 콘솔이 있으면 true.
#[cfg(windows)]
fn ensure_console() -> bool {
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Console::{
            AttachConsole, GetConsoleWindow, ATTACH_PARENT_PROCESS,
        };
        if GetConsoleWindow() == HWND::default() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        GetConsoleWindow() != HWND::default()
    }
}

/// 모드 플래그가 하나도 없는 순수 기본 호출인지.
fn is_bare_default(cli: &Cli) -> bool {
    !(cli.self_check
        || cli.register_startup
        || cli.unregister_startup
        || cli.startup_status
        || cli.check_update
        || cli.update
        || cli.inspect
        || cli.dump_tree
        || cli.restore_and_exit
        || cli.off
        || cli.shadow
        || cli.watch
        || cli.apply
        || cli.tray)
        && !cli.stop
}

fn normalize_default_mode(cli: &mut Cli) {
    if has_diagnostic_or_control_mode(cli) {
        return;
    }
    if is_bare_default(cli) {
        cli.watch = true;
        cli.apply = true;
    }
    if (cli.watch || cli.tray) && !cli.shadow {
        cli.apply = true;
    }
}

fn has_diagnostic_or_control_mode(cli: &Cli) -> bool {
    cli.self_check
        || cli.inspect
        || cli.dump_tree
        || cli.off
        || cli.restore_and_exit
        || cli.stop
        || cli.check_update
        || cli.update
        || cli.register_startup
        || cli.unregister_startup
        || cli.startup_status
}

/// 트레이 상주 감시 진입 여부.
///
/// - `--tray`: 항상 상주 (콘솔이 있어도 떼고 상주한다).
/// - 콘솔 없음 + 모드 미지정(더블클릭·시작프로그램): 상주.
///   출력할 곳이 없으므로 1회성 shadow로 플래시 종료하지 않는다.
/// - 그 외: 기존 동작 유지 (콘솔 one-shot 진단·적용, 콘솔 watch 등).
fn should_enter_tray(has_console: bool, cli: &Cli) -> bool {
    !has_diagnostic_or_control_mode(cli) && (cli.tray || (!has_console && is_bare_default(cli)))
}

fn discover_target_pid() -> Option<u32> {
    #[cfg(windows)]
    {
        qt6_win32::find_pids_by_name("KakaoTalkUI.exe")
            .into_iter()
            .next()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 실행 중 타깃의 빌드 검증 상세 (서명·해시 상태).
/// 전체 경로는 출력하지 않는다 (사용자명 등 PII 차단): 파일명과
/// 불리언 판정만 보고한다.
#[cfg(windows)]
fn inspect_build(profile: &LayoutProfile, pid: u32) -> serde_json::Value {
    use qt6_engine::verifier::sha256_file_hex;
    let exe_path = qt6_win32::image_path_of_pid(pid).unwrap_or_default();
    let file_name = exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_string();
    let sha = if exe_path.is_empty() {
        String::new()
    } else {
        sha256_file_hex(&exe_path).unwrap_or_default()
    };
    let signature_valid = !exe_path.is_empty() && qt6_win32::embedded_signature_is_valid(&exe_path);
    serde_json::json!({
        "exe_file_name": file_name,
        "hash_match": !sha.is_empty() && profile.matches_hash(&sha),
        "signature_valid": signature_valid,
        "verified": !sha.is_empty()
            && profile.matches_hash(&sha)
            && signature_valid
            && profile.matches_executable(&file_name),
    })
}

fn run_inspect(profile: &LayoutProfile, cli: &Cli) {
    let pid = discover_target_pid();
    #[cfg(windows)]
    let verification = pid.map(|p| inspect_build(profile, p));
    #[cfg(not(windows))]
    let verification: Option<serde_json::Value> = None;
    if cli.json {
        println!(
            "{}",
            serde_json::json!({
                "profile_id": profile.profile_id,
                "channel": profile.channel,
                "expected_exe": profile.binary.executable_name,
                "expected_version": profile.binary.product_version,
                "expected_sha256": profile.binary.sha256,
                "target_pid": pid,
                "verification": verification,
                "note": "no PII collected",
            })
        );
        return;
    }
    println!("profile: {}", profile.profile_id);
    println!(
        "target: {} {}",
        profile.binary.executable_name, profile.binary.product_version
    );
    match pid {
        Some(p) => {
            println!("target_pid: {p}");
            match &verification {
                Some(v) => println!(
                    "build: exe={} hash_match={} signature_valid={} verified={}",
                    v["exe_file_name"], v["hash_match"], v["signature_valid"], v["verified"]
                ),
                None => println!("build: unavailable on this platform"),
            }
        }
        None => println!("target_pid: NOT_FOUND (KakaoTalkUI.exe not running?)"),
    }
}

fn run_startup(cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = cli;
        eprintln!("error: startup registration requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_app::settings::AppSettings;
        let paths = config::runtime_paths();
        if cli.unregister_startup {
            if qt6_win32::delete_run_command() {
                let mut s = AppSettings::load(&paths.settings_file);
                s.watch_on_startup = false;
                let _ = s.save(&paths.settings_file);
                println!("startup: unregistered");
            } else {
                eprintln!("error: failed to remove startup entry");
                exit_code_for(5);
            }
            return;
        }
        if cli.register_startup {
            let exe = std::env::current_exe()
                .unwrap_or_else(|_| PathBuf::from("kakaotalk-qt6-adblocker.exe"));
            // 기본 트레이 실행은 광고 영역 정리. --shadow 등록은 관찰만 한다.
            let command = format!(
                "\"{}\" --tray{}",
                exe.display(),
                if cli.shadow { " --shadow" } else { "" }
            );
            if qt6_win32::set_run_command(&command) && qt6_win32::ensure_startup_approved_enabled()
            {
                let mut s = AppSettings::load(&paths.settings_file);
                s.watch_on_startup = true;
                let _ = s.save(&paths.settings_file);
                qt6_app::log::log_event(
                    &paths.log_file,
                    "startup registered (tray; selected mode)",
                );
                println!("startup: registered: {command}");
            } else {
                eprintln!("error: failed to write startup entry");
                exit_code_for(5);
            }
            return;
        }
        match qt6_win32::get_run_command() {
            Some(cmd) => println!("startup: registered: {cmd}"),
            None => println!("startup: not registered"),
        }
    }
}

fn effective_redact(cli: &Cli) -> bool {
    cli.redact && !cli.no_redact
}

fn mask_title(title: &str, redact: bool) -> String {
    if !redact {
        return title.to_string();
    }
    const KEEP: [&str; 5] = [
        "카카오톡",
        "KakaoTalkUI",
        "AdFit NAS Advertisement",
        "Chrome Legacy Window",
        "Chrome_WidgetWin",
    ];
    for k in KEEP {
        if title.contains(k) {
            return title.to_string();
        }
    }
    "***".to_string()
}

fn run_dump_tree(profile: &LayoutProfile, cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = profile;
        eprintln!("error: dump-tree requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_win32::{RealWin32, SnapshotBuilder};
        let Some(pid) = discover_target_pid() else {
            eprintln!("error: KakaoTalkUI.exe not running");
            exit_code_for(6);
        };
        let backend = RealWin32::new();
        let builder = SnapshotBuilder::new(&backend, pid);
        let (nodes, main, stats) = builder.build();
        let tree: Vec<_> = nodes
            .iter()
            .map(|n| {
                serde_json::json!({
                    "hwnd": n.hwnd,
                    "pid": n.pid,
                    "class": n.class_name,
                    "title": mask_title(&n.title, effective_redact(cli)),
                    "visible": n.visible,
                    "rect": n.rect,
                    "owner": n.owner,
                    "ex_style": format!("{:#X}", n.ex_style),
                    "has_adfit_child": n.has_adfit_child,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "profile_id": profile.profile_id,
                "target_pid": pid,
                "main_hwnd": main.map(|m| m.hwnd),
                "stats": {"top_seen": stats.top_seen, "top_kept": stats.top_kept, "incomplete": stats.incomplete},
                "windows": tree,
            })
        );
    }
}

fn poll_rounds(cli: &Cli) -> u32 {
    cli.rounds.max(1)
}

fn run_shadow(profile: &LayoutProfile, cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = profile;
        eprintln!("error: shadow observation requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_engine::Engine;
        use qt6_win32::RealWin32;
        let Some(pid) = discover_target_pid() else {
            eprintln!("error: KakaoTalkUI.exe not running");
            exit_code_for(6);
        };
        if qt6_win32::ensure_default_desktop().is_err() {
            eprintln!("warning: desktop binding unavailable, continuing");
        }
        let backend = RealWin32::new();
        let mut engine = Engine::new();
        engine.profile_rule = Some(profile.rules.bottom_banner.clone());
        engine.profile_allows_mutation = profile.allow_mutation;
        // 빌드 검증은 해시·서명 확인 후 true. 무조작이므로 보수적으로
        // 검증 실패해도 shadow는 계속한다 (관찰 전용).
        let build_verified = verify_current_build(profile, pid);
        for round in 0..poll_rounds(cli) {
            let rows = engine.shadow(&backend, pid, build_verified);
            let confirmed = rows.iter().filter(|r| r.decision == "CONFIRMED_AD").count();
            if cli.json || round == 0 {
                println!(
                    "{}",
                    serde_json::json!({
                        "mode": "shadow",
                        "round": round,
                        "target_pid": pid,
                        "confirmed_ads": confirmed,
                        "mutations": 0,
                        "rows": rows,
                    })
                );
            } else {
                println!("round {round}: confirmed_ads={confirmed} mutations=0");
            }
            if round + 1 < poll_rounds(cli) {
                std::thread::sleep(std::time::Duration::from_millis(cli.interval_ms));
            }
        }
        let _ = backend;
    }
}

#[cfg(windows)]
fn verify_current_build(profile: &LayoutProfile, pid: u32) -> bool {
    use qt6_engine::verifier::sha256_file_hex;
    use qt6_engine::{ProcessInfo, TargetVerifier};
    // qt6-win32 프로세스 헬퍼 재사용 (참조 저장소 process.rs 이식분).
    let (exe_path, start) = match (
        qt6_win32::image_path_of_pid(pid),
        qt6_win32::process_start_time(pid),
    ) {
        (Some(p), Some(s)) => (p, s),
        _ => return false,
    };
    let sha = sha256_file_hex(&exe_path).unwrap_or_default();
    // Authenticode 내장 서명의 OS 신뢰 체인 검증 (지문 대조 아님).
    let signature_valid = qt6_win32::embedded_signature_is_valid(&exe_path);
    let verifier = TargetVerifier::new(profile.clone());
    verifier
        .verify(
            &ProcessInfo {
                pid,
                exe_path,
                process_start: start,
            },
            &sha,
            signature_valid,
            None, // 버전 검사는 생략: 해시 핀이 동일 바이너리를 고정한다
        )
        .is_ok()
}

fn run_apply(profile: &LayoutProfile, cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = profile;
        eprintln!("error: apply requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_engine::Engine;
        use qt6_win32::RealWin32;
        let Some(pid) = discover_target_pid() else {
            eprintln!("error: KakaoTalkUI.exe not running");
            exit_code_for(6);
        };
        // I15: 설정 트랜잭션 직렬화. 5초 대기 후에도 못 잡으면 중단.
        let _config_guard = match qt6_win32::ConfigMutex::acquire() {
            Ok(g) => g,
            Err(_) => {
                eprintln!("error: configuration is busy (another instance holds it)");
                exit_code_for(6);
            }
        };
        if !verify_current_build(profile, pid) {
            eprintln!("error: unverified build (hash/signature/path mismatch) — no touch");
            exit_code_for(3);
        }
        if !profile.allow_mutation {
            eprintln!(
                "warning: profile allow_mutation=false; explicit --apply continues only for verified build"
            );
        }
        let _ = qt6_win32::ensure_default_desktop();
        let mut backend = RealWin32::new();
        let start = qt6_win32::process_start_time(pid).unwrap_or(0);
        let mut engine = Engine::new();
        engine.profile_rule = Some(profile.rules.bottom_banner.clone());
        engine.profile_allows_mutation = profile.allow_mutation;
        let paths = config::runtime_paths();
        engine.load_journal(&paths.journal_file);
        // I16: 이전 실행분이 같은 프로세스에서 다시 보이면 재등장 기록.
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let respawns = engine.detect_respawns(&backend, pid, start, now_ms);
        if engine.respawn_circuit_open {
            let _ = engine.save_journal(&paths.journal_file);
            println!(
                "{}",
                serde_json::json!({
                    "mode": "apply",
                    "hidden": [],
                    "mutations": 0,
                    "respawns_detected": respawns,
                    "stopped": "RespawnCircuitOpen: ad reappears on its own; mutation suspended",
                })
            );
            return;
        }
        // I15: 경쟁 뮤테이터 실행 중이면 새 mutation 중단.
        let conflicts = qt6_win32::find_conflicting_mutators(std::process::id());
        engine.conflicting_mutator = !conflicts.is_empty();
        let outcome = engine.apply(&mut backend, pid, start, true);
        let save_err = engine
            .save_journal(&paths.journal_file)
            .err()
            .map(|e| e.to_string());
        qt6_app::log::log_event(
            &paths.log_file,
            &format!(
                "apply pid={pid} mutations={} hidden={:?} denied={:?}",
                outcome.mutations, outcome.hidden, outcome.denied
            ),
        );
        println!(
            "{}",
            serde_json::json!({
                "mode": "apply",
                "hidden": outcome.hidden,
                "denied": outcome.denied.iter().map(|(h, r)| serde_json::json!({"hwnd": h, "reason": r})).collect::<Vec<_>>(),
                "mutations": outcome.mutations,
                "profile_override": outcome.profile_override,
                "respawns_detected": respawns,
                "conflicting_mutators": conflicts.iter().map(|(p, n)| serde_json::json!({"pid": p, "image": n})).collect::<Vec<_>>(),
                "journal": paths.journal_file,
                "journal_save_error": save_err,
                "note": "run --off or --restore-and-exit (or restart KakaoTalk) to restore",
            })
        );
        let _ = cli;
    }
}

fn run_restore(profile: &LayoutProfile, cli: &Cli, exit_after: bool) {
    #[cfg(not(windows))]
    {
        let _ = (profile, exit_after);
        eprintln!("error: restore requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_engine::Engine;
        use qt6_win32::RealWin32;
        let _ = profile;
        let mut backend = RealWin32::new();
        let mut engine = Engine::new();
        let paths = config::runtime_paths();
        let (journal, loaded) = {
            let (j, ok) = qt6_engine::RestoreJournal::load(&paths.journal_file);
            (j, ok)
        };
        engine.journal = journal;
        let (current_pid, current_start) = match discover_target_pid() {
            Some(pid) => (pid, qt6_win32::process_start_time(pid).unwrap_or(0)),
            None => (0, 0),
        };
        // 죽은 소유자 항목 정리: 영원히 복원 불가하므로 복원 시도 전에
        // AlreadyGone으로 종료한다. 열거 실패(None)면 오판 방지로 건너뛴다.
        let mut records = match qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE) {
            Some(live) => engine.journal.prune_dead_entries(current_pid, &live),
            None => Vec::new(),
        };
        records.extend(engine.restore(&mut backend, current_pid, current_start));
        let save_err = engine
            .save_journal(&paths.journal_file)
            .err()
            .map(|e| e.to_string());
        qt6_app::log::log_event(
            &config::runtime_paths().log_file,
            &format!("restore records={}", records.len()),
        );
        let failed = records
            .iter()
            .filter(|r| r.status == qt6_engine::RestoreStatus::Failed)
            .count();
        if cli.json {
            println!(
                "{}",
                serde_json::json!({
                    "mode": if exit_after { "restore-and-exit" } else { "off" },
                    "journal_loaded": loaded,
                    "journal": paths.journal_file,
                    "records": records,
                    "journal_save_error": save_err,
                })
            );
        } else if records.is_empty() {
            println!("nothing to restore (journal empty or target not running).");
        } else {
            for r in &records {
                println!("hwnd={} {:?}: {}", r.hwnd, r.status, r.detail);
            }
        }
        // R05: 복원 실패가 있으면 종료 코드 5.
        if exit_after {
            std::process::exit(if failed > 0 { 5 } else { 0 });
        } else if failed > 0 {
            exit_code_for(5);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_bare_default, next_suspend_state, normalize_default_mode, should_enter_tray};
    use clap::Parser as _;

    fn cli_of(args: &[&str]) -> super::Cli {
        let mut full = vec!["prog"];
        full.extend_from_slice(args);
        super::Cli::try_parse_from(full).unwrap()
    }

    #[test]
    fn tray_routing_defaults() {
        let bare = cli_of(&[]);
        assert!(is_bare_default(&bare));
        // 더블클릭·시작프로그램(무콘솔) → 상주.
        assert!(should_enter_tray(false, &bare));
        // 터미널 기본 호출 → 기존 1회성 shadow 유지.
        assert!(!should_enter_tray(true, &bare));
        // --tray는 콘솔 유무와 무관하게 상주.
        let tray = cli_of(&["--tray"]);
        assert!(!is_bare_default(&tray));
        assert!(should_enter_tray(true, &tray));
        assert!(should_enter_tray(false, &tray));
        // 명시적 콘솔 watch는 상주로 가로채지 않는다.
        let watch = cli_of(&["--watch"]);
        assert!(!is_bare_default(&watch));
        assert!(!should_enter_tray(true, &watch));
        // 명시적 one-shot은 무콘솔에서도 유지된다.
        let apply = cli_of(&["--apply"]);
        assert!(!should_enter_tray(false, &apply));
        let shadow = cli_of(&["--shadow"]);
        assert!(!should_enter_tray(false, &shadow));
    }

    #[test]
    fn default_launch_applies_layout_but_diagnostics_stay_read_only() {
        for args in [&[][..], &["--tray"][..], &["--watch"][..]] {
            let mut cli = cli_of(args);
            normalize_default_mode(&mut cli);
            assert!(cli.apply);
            assert!(cli.watch || cli.tray);
            assert!(!cli.no_reflow);
        }
        for args in [
            &["--shadow"][..],
            &["--tray", "--shadow"][..],
            &["--watch", "--shadow"][..],
            &["--inspect"][..],
            &["--dump-tree"][..],
            &["--self-check"][..],
            &["--stop"][..],
            &["--inspect", "--tray"][..],
            &["--dump-tree", "--watch"][..],
            &["--self-check", "--tray"][..],
        ] {
            let mut cli = cli_of(args);
            normalize_default_mode(&mut cli);
            assert!(!cli.apply, "{args:?} must not start mutations");
        }
        assert!(super::Cli::try_parse_from(["prog", "--apply", "--shadow"]).is_err());
        let mut legacy = cli_of(&["--no-reflow"]);
        normalize_default_mode(&mut legacy);
        assert!(legacy.watch && legacy.apply && legacy.no_reflow);
    }

    #[test]
    fn suspend_latches_on_failure_and_releases_after_three_passes() {
        // 정상이면 중단 없음.
        assert_eq!(next_suspend_state(false, 0, true), (false, 0));
        // 실패 1회로 즉시 중단.
        assert_eq!(next_suspend_state(false, 0, false), (true, 0));
        // 중단 중 실패하면 streak 리셋.
        assert_eq!(next_suspend_state(true, 2, false), (true, 0));
        // 중단 중 성공이 쌓인다.
        assert_eq!(next_suspend_state(true, 0, true), (true, 1));
        assert_eq!(next_suspend_state(true, 1, true), (true, 2));
        // 연속 3회 성공에 해제.
        assert_eq!(next_suspend_state(true, 2, true), (false, 0));
        // saturating: 큰 streak도 해제된다.
        assert_eq!(next_suspend_state(true, u32::MAX, true), (false, 0));
    }
}
