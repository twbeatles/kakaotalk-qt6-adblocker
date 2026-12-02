//! 단일 인스턴스 가드 (SRP: 변경 동작의 상호배제만 담당).

use super::exit::exit_code_for;

/// 변경 동작 전 단일 인스턴스 확보. 이미 실행 중이면 종료 코드 6.
///
/// 두 번째 인스턴스는 절대 조용히 끝나지 않는다: 콘솔 실행이면 stderr로,
/// 콘솔 없는 GUI 실행(더블클릭·로그인 시작)이면 메시지 박스로 알리고,
/// 앱 로그에도 거부 흔적을 남긴다.
pub fn guard_single_instance() {
    #[cfg(windows)]
    {
        match acquire_instance(resume_wait()) {
            Ok((_guard, scope)) => {
                // Global 확보 실패 시 세션 범위로만 보호되므로 기록한다.
                if scope == qt6_win32::MutexScope::Local {
                    qt6_app::log::log_event(
                        &qt6_app::config::runtime_paths().log_file,
                        "single instance: Global namespace unavailable; session-local guard only",
                    );
                }
                // 프로세스 종료까지 유지해야 하므로 의도적으로 해제하지 않는다.
                std::mem::forget(_guard);
            }
            Err(_) => {
                reject_second_instance(super::console::ensure_console());
            }
        }
    }
}

/// 업데이트 실패 뒤 다시 띄운 상주는 아직 끝나지 않은 `--update` 프로세스가
/// 뮤텍스를 쥐고 있으므로 잠시 기다린다. 표식은 자식에게 새지 않게 지운다.
#[cfg(windows)]
fn resume_wait() -> std::time::Duration {
    let key = crate::commands::RESUME_DELAY_ENV;
    if std::env::var_os(key).is_none() {
        return std::time::Duration::ZERO;
    }
    // SAFETY: 시작 직후 단일 스레드에서 호출된다 (후크·트레이 스레드 생성 전).
    unsafe { std::env::remove_var(key) };
    std::time::Duration::from_secs(15)
}

/// `wait` 동안 단일 인스턴스 뮤텍스 확보를 다시 시도한다 (0이면 1회).
/// 상주가 보유한 가드(Global 우선)와 같은 네임스페이스를 확인한다.
#[cfg(windows)]
fn acquire_instance(
    wait: std::time::Duration,
) -> Result<(qt6_win32::InstanceMutex, qt6_win32::MutexScope), qt6_win32::AlreadyRunning> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        match qt6_win32::InstanceMutex::acquire_cross_session() {
            Ok(pair) => return Ok(pair),
            Err(busy) if std::time::Instant::now() >= deadline => return Err(busy),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    }
}

/// 중복 실행 거부 안내 채널 (순수 판정: 테스트 주입용).
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectionChannel {
    Console,
    MessageBox,
}

/// 콘솔이 있으면 stderr로, 없으면(GUI 실행) 메시지 박스로 알린다.
#[cfg(windows)]
pub fn rejection_channel(has_console: bool) -> RejectionChannel {
    if has_console {
        RejectionChannel::Console
    } else {
        RejectionChannel::MessageBox
    }
}

/// 두 번째 인스턴스 거부: 로그 기록 + 가시 안내 후 종료 코드 6.
#[cfg(windows)]
fn reject_second_instance(has_console: bool) -> ! {
    qt6_app::log::log_event(
        &qt6_app::config::runtime_paths().log_file,
        "second instance rejected (already running)",
    );
    match rejection_channel(has_console) {
        RejectionChannel::Console => {
            eprintln!("error: another instance is already running");
            eprintln!("hint: 상주 감시기(트레이)는 `--stop`으로 복원·종료한 뒤 다시 실행하세요");
        }
        RejectionChannel::MessageBox => {
            qt6_win32::notify_already_running();
        }
    }
    exit_code_for(6);
}

/// 상주 감시기 중지 요청 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopOutcome {
    /// 실행 중인 인스턴스가 없었다 (요청 파일을 남기지 않는다).
    NotRunning,
    /// 요청 후 인스턴스가 종료했다.
    Stopped { restored: bool },
    /// 요청은 남겼지만 대기 시간 안에 종료를 확인하지 못했다.
    TimedOut,
}

/// 상주 감시기에 복원 후 종료를 요청하고, 단일 인스턴스 뮤텍스가 풀릴
/// 때까지 `wait`만큼 기다린다. `hold`면 확보한 뮤텍스를 프로세스 끝까지
/// 유지한다 (이어서 변경 작업을 하는 `--update` 등).
#[cfg(windows)]
pub fn stop_running_watcher(wait: std::time::Duration, hold: bool) -> std::io::Result<StopOutcome> {
    stop_running_watcher_with(&qt6_app::config::runtime_paths(), wait, hold, || {
        qt6_win32::InstanceMutex::acquire_cross_session()
            .ok()
            .map(|(guard, _)| guard)
    })
}

#[cfg(windows)]
fn stop_running_watcher_with(
    paths: &qt6_app::config::RuntimePaths,
    wait: std::time::Duration,
    hold: bool,
    acquire: impl Fn() -> Option<qt6_win32::InstanceMutex>,
) -> std::io::Result<StopOutcome> {
    let keep = |guard: qt6_win32::InstanceMutex| {
        if hold {
            std::mem::forget(guard);
        }
    };
    if let Some(guard) = acquire() {
        keep(guard);
        return Ok(StopOutcome::NotRunning);
    }
    let request = qt6_app::exit_report::write_stop_request(&paths.watch_stop_request())?;
    let deadline = std::time::Instant::now() + wait;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let Some(guard) = acquire() {
            let restored =
                qt6_app::exit_report::read_exit_result(&paths.watch_exit_result(), &request)
                    == Some(true);
            keep(guard);
            return Ok(StopOutcome::Stopped { restored });
        }
        if std::time::Instant::now() >= deadline {
            return Ok(StopOutcome::TimedOut);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn rejection_channel_follows_console_presence() {
        assert_eq!(rejection_channel(true), RejectionChannel::Console);
        assert_eq!(rejection_channel(false), RejectionChannel::MessageBox);
    }

    #[test]
    fn stop_distinguishes_no_watcher_confirmed_and_missing_results() {
        use qt6_app::{config::RuntimePaths, exit_report};
        use std::time::{Duration, Instant};
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let leaf = format!("qt6adb-stop-fixture-{}-{stamp}", std::process::id());
        let folder = std::env::temp_dir().join(&leaf);
        std::fs::create_dir(&folder).unwrap();
        let paths = RuntimePaths {
            appdata_dir: folder.clone(),
            settings_file: folder.join("settings.json"),
            profiles_file: folder.join("profiles.json"),
            log_file: folder.join("test.log"),
            journal_file: folder.join("journal.json"),
        };
        let name: Vec<u16> = format!("Local\\{leaf}").encode_utf16().chain([0]).collect();
        let acquire =
            || qt6_win32::InstanceMutex::acquire_named(windows::core::PCWSTR(name.as_ptr())).ok();
        let wait = Duration::from_secs(3);
        assert_eq!(
            stop_running_watcher_with(&paths, wait, false, acquire).unwrap(),
            StopOutcome::NotRunning,
        );
        assert!(!paths.watch_stop_request().exists());
        for confirm in [true, false] {
            std::thread::scope(|scope| {
                let (ready, waiting) = std::sync::mpsc::channel();
                let worker_paths = &paths;
                scope.spawn(move || {
                    let _guard = acquire().unwrap();
                    ready.send(()).unwrap();
                    let deadline = Instant::now() + wait;
                    loop {
                        if let Some(request) =
                            exit_report::take_stop_request(&worker_paths.watch_stop_request())
                        {
                            if confirm {
                                let result = exit_report::summarize_exit(true, None, 0, 0, true);
                                exit_report::write_exit_result(
                                    &worker_paths.watch_exit_result(),
                                    &result,
                                    Some(&request),
                                )
                                .unwrap();
                            }
                            return;
                        }
                        assert!(Instant::now() < deadline, "stop request did not arrive");
                        std::thread::sleep(Duration::from_millis(10));
                    }
                });
                waiting.recv().unwrap();
                assert_eq!(
                    stop_running_watcher_with(&paths, wait, false, acquire).unwrap(),
                    StopOutcome::Stopped { restored: confirm },
                );
            });
        }
        std::fs::remove_file(paths.watch_exit_result()).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
