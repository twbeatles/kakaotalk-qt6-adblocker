//! 단일 인스턴스 가드 (SRP: 변경 동작의 상호배제만 담당).

use super::exit::exit_code_for;

/// 변경 동작 전 단일 인스턴스 확보. 이미 실행 중이면 종료 코드 6.
///
/// 두 번째 인스턴스는 절대 조용히 끝나지 않는다: 콘솔 실행이면 stderr로,
/// 콘솔 없는 GUI 실행(더블클릭·로그인 시작)이면 메시지 박스로 알리고,
/// 앱 로그에도 거부 흔적을 남긴다.
pub fn guard_single_instance() {
    #[cfg(windows)]
    guard_instance(false);
}

#[cfg(windows)]
pub fn guard_watcher_instance() {
    guard_instance(true);
}

#[cfg(windows)]
fn guard_instance(watcher: bool) {
    let paths = qt6_app::config::runtime_paths();
    match acquire_instance(&paths, resume_wait(), watcher) {
        Ok((_guard, scope)) => {
            // Global 확보 실패 시 세션 범위로만 보호되므로 기록한다.
            if scope == qt6_win32::MutexScope::Local {
                qt6_app::log::log_event(
                    &qt6_app::config::runtime_paths().log_file,
                    "single instance: Local mutex and a shared app-data file lock",
                );
            }
            // 프로세스 종료까지 유지해야 하므로 의도적으로 해제하지 않는다.
            std::mem::forget(_guard);
        }
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
            reject_second_instance(super::console::ensure_console());
        }
        Err(error) => {
            let message = format!("상주 상태 파일의 사용 권한을 확인하세요: {error}");
            qt6_app::log::log_event(&paths.log_file, &message);
            if super::console::ensure_console() {
                eprintln!("{message}");
            } else {
                qt6_win32::show_message_box("카카오톡 Qt6 광고 차단기", &message, true);
            }
            exit_code_for(6);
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
    paths: &qt6_app::config::RuntimePaths,
    wait: std::time::Duration,
    watcher: bool,
) -> std::io::Result<(RuntimeGuard, qt6_win32::MutexScope)> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        let result = (|| {
            let _signal = if watcher {
                Some(lock_stop_signal(paths)?)
            } else {
                None
            };
            let pair = acquire_runtime_guard(paths)?.ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::WouldBlock, "instance already running")
            })?;
            if watcher {
                remove_stop_request(paths)?;
            }
            Ok(pair)
        })();
        if result.is_ok() || std::time::Instant::now() >= deadline {
            return result;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

#[cfg(windows)]
struct RuntimeGuard {
    _mutex: qt6_win32::InstanceMutex,
    _shared: std::fs::File,
}

#[cfg(windows)]
fn acquire_runtime_guard(
    paths: &qt6_app::config::RuntimePaths,
) -> std::io::Result<Option<(RuntimeGuard, qt6_win32::MutexScope)>> {
    let Ok((mutex, scope)) = qt6_win32::InstanceMutex::acquire_cross_session() else {
        return Ok(None);
    };
    match exclusive_file(&paths.appdata_dir, "watch-instance.lock") {
        Ok(file) => Ok(Some((
            RuntimeGuard {
                _mutex: mutex,
                _shared: file,
            },
            scope,
        ))),
        Err(error) if sharing_violation(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(windows)]
fn exclusive_file(root: &std::path::Path, name: &str) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::create_dir_all(root)?;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(root.join(name))
}

#[cfg(windows)]
fn sharing_violation(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(32 | 33))
}

#[cfg(windows)]
fn lock_stop_signal(paths: &qt6_app::config::RuntimePaths) -> std::io::Result<std::fs::File> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match exclusive_file(&paths.appdata_dir, "watch-signal.lock") {
            Err(error) if sharing_violation(&error) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

#[cfg(windows)]
fn remove_stop_request(paths: &qt6_app::config::RuntimePaths) -> std::io::Result<()> {
    match std::fs::remove_file(paths.watch_stop_request()) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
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
            // 상주 인스턴스가 트레이를 띄웠으면 그 아이콘에서 "이미 실행 중"
            // 풍선을 보인다 (아이콘 위치를 함께 알려준다). 트레이가 아직
            // 없거나 찾지 못하면 메시지 박스로 안내한다.
            if !qt6_win32::signal_running_instance() {
                qt6_win32::notify_already_running();
            }
        }
    }
    exit_code_for(6);
}

/// 상주 감시기 중지 요청 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopOutcome {
    /// 실행 중인 인스턴스가 없었다 (요청 파일을 남기지 않는다).
    NotRunning { reflow_pending: bool },
    /// 요청 후 인스턴스가 종료했다.
    Stopped { restored: bool },
    /// 대기 시간 안에 종료를 확인하지 못했다. `withdrawn`이면 요청을 거둬
    /// 상주가 계속 실행되고, 아니면 요청이 남아 뒤늦게 종료할 수 있다.
    TimedOut { withdrawn: bool },
}

/// 상주 감시기에 복원 후 종료를 요청하고, 단일 인스턴스 뮤텍스가 풀릴
/// 때까지 `wait`만큼 기다린다. `hold`면 확보한 뮤텍스를 프로세스 끝까지
/// 유지한다 (이어서 변경 작업을 하는 `--update` 등). 이 호출자는 시간 안에
/// 확보하지 못하면 작업을 포기하므로 자기가 낸 요청도 거둔다: 남겨 두면
/// 상주가 뒤늦게 종료해 차단이 꺼진 채 남는다. `--stop`은 요청을 유지한다.
#[cfg(windows)]
pub fn stop_running_watcher(wait: std::time::Duration, hold: bool) -> std::io::Result<StopOutcome> {
    let paths = qt6_app::config::runtime_paths();
    stop_running_watcher_with(&paths, wait, hold, || {
        acquire_runtime_guard(&paths).map(|guard| guard.map(|(guard, _)| guard))
    })
}

/// 이미 종료 중인 상주를 더 기다려 주는 시간 (헬퍼 복원 최대 15초 포함).
#[cfg(windows)]
const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(30);
/// 요청을 거두기 직전에 상주가 읽었는지 확인하는 시간.
#[cfg(windows)]
const WITHDRAW_SETTLE: std::time::Duration = std::time::Duration::from_secs(1);

/// 자기 요청을 거둔다. 새 요청으로 바뀌었으면 손대지 않는다.
#[cfg(windows)]
fn withdraw_stop_request(
    paths: &qt6_app::config::RuntimePaths,
    request: &str,
) -> std::io::Result<bool> {
    let _signal = lock_stop_signal(paths)?;
    let current = qt6_app::exit_report::take_stop_request(&paths.watch_stop_request());
    if current.as_deref() != Some(request) {
        return Ok(false);
    }
    remove_stop_request(paths)?;
    Ok(true)
}

#[cfg(windows)]
fn stop_running_watcher_with<G>(
    paths: &qt6_app::config::RuntimePaths,
    wait: std::time::Duration,
    hold: bool,
    acquire: impl Fn() -> std::io::Result<Option<G>>,
) -> std::io::Result<StopOutcome> {
    let keep = |guard: G| {
        if hold {
            std::mem::forget(guard);
        }
    };
    let (request, shared) = {
        let _signal = lock_stop_signal(paths)?;
        if let Some(guard) = acquire()? {
            remove_stop_request(paths)?;
            let mut reflow_pending =
                qt6_app::reflow::detect_unclean_shutdown(&paths.appdata_dir).is_some();
            if reflow_pending {
                let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
                if qt6_app::reflow::prune_superseded_stale_state(&paths.appdata_dir, live.as_ref())
                {
                    reflow_pending = false;
                }
            }
            keep(guard);
            return Ok(StopOutcome::NotRunning { reflow_pending });
        }
        let path = paths.watch_stop_request();
        // 먼저 있던 요청(`--stop` 등)에 합류했으면 거둘 권한이 없다.
        let shared = qt6_app::exit_report::take_stop_request(&path).is_some();
        (qt6_app::exit_report::write_stop_request(&path)?, shared)
    };
    // 상주는 종료를 시작하면 요청 ID가 든 잠정 결과를 먼저 기록한다.
    let shutting_down =
        || qt6_app::exit_report::read_exit_result(&paths.watch_exit_result(), &request).is_some();
    let mut deadline = std::time::Instant::now() + wait;
    let mut withdrawn = false;
    let mut extended = false;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let Some(guard) = acquire()? {
            let restored =
                qt6_app::exit_report::read_exit_result(&paths.watch_exit_result(), &request)
                    == Some(true);
            keep(guard);
            return Ok(StopOutcome::Stopped { restored });
        }
        if std::time::Instant::now() < deadline {
            continue;
        }
        if !hold || shared || extended {
            return Ok(StopOutcome::TimedOut { withdrawn: false });
        }
        if shutting_down() {
            extended = true;
            deadline = std::time::Instant::now() + SHUTDOWN_GRACE;
        } else if withdrawn {
            return Ok(StopOutcome::TimedOut { withdrawn: true });
        } else {
            withdrawn = withdraw_stop_request(paths, &request)?;
            if !withdrawn {
                return Ok(StopOutcome::TimedOut { withdrawn: false });
            }
            deadline = std::time::Instant::now() + WITHDRAW_SETTLE;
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
    fn independent_local_guards_cannot_share_runtime_files_concurrently() {
        let dir = std::env::temp_dir().join(format!("qt6adb-runtime-lock-{}", std::process::id()));
        let name = "watch-instance.lock";
        let first = exclusive_file(&dir, name).unwrap();
        std::thread::scope(|scope| {
            scope
                .spawn(|| assert!(sharing_violation(&exclusive_file(&dir, name).unwrap_err())))
                .join()
                .unwrap();
        });
        drop(first);
        drop(exclusive_file(&dir, name).unwrap());
        std::fs::remove_file(dir.join(name)).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    fn stop_fixture(label: &str) -> qt6_app::config::RuntimePaths {
        let folder =
            std::env::temp_dir().join(format!("qt6adb-stop-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir(&folder).unwrap();
        qt6_app::config::RuntimePaths {
            settings_file: folder.join("settings.json"),
            profiles_file: folder.join("profiles.json"),
            log_file: folder.join("test.log"),
            journal_file: folder.join("journal.json"),
            appdata_dir: folder,
        }
    }

    /// 입력 조건: 상주가 요청을 읽지 못한 채 시간이 지난다. 기대 결과:
    /// `--update`(hold)는 자기 요청을 거두고, `--stop`과 이미 있던 요청은 남긴다.
    #[test]
    fn only_an_abandoned_update_withdraws_its_own_stop_request() {
        let paths = stop_fixture("withdraw");
        let request = paths.watch_stop_request();
        let wait = std::time::Duration::from_millis(50);
        let busy = || Ok(None::<()>);
        assert_eq!(
            stop_running_watcher_with(&paths, wait, true, busy).unwrap(),
            StopOutcome::TimedOut { withdrawn: true }
        );
        assert!(!request.exists());
        assert_eq!(
            stop_running_watcher_with(&paths, wait, false, busy).unwrap(),
            StopOutcome::TimedOut { withdrawn: false }
        );
        assert!(request.exists());
        assert_eq!(
            stop_running_watcher_with(&paths, wait, true, busy).unwrap(),
            StopOutcome::TimedOut { withdrawn: false }
        );
        assert!(request.exists(), "`--stop`이 낸 요청은 거두지 않는다");
        std::fs::remove_dir_all(&paths.appdata_dir).unwrap();
    }

    /// 입력 조건: 상주가 종료를 시작했지만 대기 시간이 먼저 끝난다.
    /// 기대 결과: 요청을 거두지 않고 종료를 기다려 이어서 진행한다.
    #[test]
    fn update_waits_for_a_watcher_that_is_already_shutting_down() {
        use qt6_app::exit_report;
        let paths = stop_fixture("late-exit");
        let calls = std::cell::Cell::new(0);
        let outcome =
            stop_running_watcher_with(&paths, std::time::Duration::from_millis(50), true, || {
                calls.set(calls.get() + 1);
                let Some(id) = exit_report::take_stop_request(&paths.watch_stop_request()) else {
                    return Ok(None);
                };
                let restored = calls.get() >= 4;
                let summary = exit_report::ExitSummary {
                    restored_ok: restored,
                    message: "fixture".into(),
                };
                exit_report::write_exit_result(&paths.watch_exit_result(), &summary, Some(&id))?;
                Ok(restored.then_some(()))
            })
            .unwrap();
        assert_eq!(outcome, StopOutcome::Stopped { restored: true });
        std::fs::remove_dir_all(&paths.appdata_dir).unwrap();
    }

    #[test]
    fn concurrent_stop_callers_share_the_current_watcher_result() {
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
        let acquire = || {
            Ok(qt6_win32::InstanceMutex::acquire_named(windows::core::PCWSTR(name.as_ptr())).ok())
        };
        let wait = Duration::from_secs(3);
        assert_eq!(
            stop_running_watcher_with(&paths, wait, false, acquire).unwrap(),
            StopOutcome::NotRunning {
                reflow_pending: false
            },
        );
        assert!(!paths.watch_stop_request().exists());
        for confirm in [true, false] {
            let clients = std::sync::Barrier::new(3);
            std::thread::scope(|scope| {
                let (ready, waiting) = std::sync::mpsc::channel();
                let clients_ref = &clients;
                let (busy, both_busy) = std::sync::mpsc::channel();
                let worker_paths = &paths;
                scope.spawn(move || {
                    let _signal = lock_stop_signal(worker_paths).unwrap();
                    let _guard = acquire().unwrap().unwrap();
                    remove_stop_request(worker_paths).unwrap();
                    drop(_signal);
                    ready.send(()).unwrap();
                    both_busy.recv_timeout(wait).unwrap();
                    both_busy.recv_timeout(wait).unwrap();
                    let _signal = lock_stop_signal(worker_paths).unwrap();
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
                let mut callers = Vec::new();
                for _ in 0..2 {
                    let busy = busy.clone();
                    let paths = &paths;
                    callers.push(scope.spawn(move || {
                        let first = std::cell::Cell::new(true);
                        clients_ref.wait();
                        stop_running_watcher_with(paths, wait, false, || {
                            let guard = acquire()?;
                            if first.replace(false) {
                                assert!(guard.is_none());
                                busy.send(()).unwrap();
                            }
                            Ok(guard)
                        })
                        .unwrap()
                    }));
                }
                clients.wait();
                for caller in callers {
                    assert_eq!(
                        caller.join().unwrap(),
                        StopOutcome::Stopped { restored: confirm }
                    );
                }
            });
        }
        std::fs::remove_file(paths.watch_exit_result()).unwrap();
        std::fs::remove_file(paths.watch_stop_request()).unwrap();
        std::fs::remove_file(folder.join("watch-signal.lock")).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
