//! 업데이트 명령 (SRP: 확인·스테이징만 담당).

use crate::cli::Cli;
use crate::runtime::exit_code_for;
use qt6_app::{config, update};

pub fn run_check_update(cli: &Cli) {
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

pub fn run_update(cli: &Cli) {
    if !cfg!(windows) {
        eprintln!("error: update requires Windows (Win32)");
        exit_code_for(2);
    }
    if !update::try_begin_update() {
        eprintln!("error: another update is already in progress");
        exit_code_for(6);
    }
    let mut watcher_stopped = false;
    let result = (|| {
        // 새 버전이 있을 때만 상주 감시기를 멈춘다: 최신이면 아무것도 끄지 않는다.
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
        // 실행 중이던 상주 감시기를 멈췄을 때만 교체 후 다시 실행한다.
        // 상주가 없던 콘솔 `--update`는 "업데이트만" 하고 끝난다.
        let mut staged = update::prepare_update(&manifest, false)?;
        watcher_stopped = match acquire_instance_for_update() {
            Ok(stopped) => stopped,
            Err(error) => {
                update::discard_staged(&staged);
                eprintln!("error: {error}");
                notify_without_console(&error);
                exit_code_for(6);
            }
        };
        staged.relaunch = watcher_stopped;
        if let Err(error) = update::launch_helper(&staged) {
            update::discard_staged(&staged);
            return Err(error);
        }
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
            qt6_app::log::log_event(
                &config::runtime_paths().log_file,
                &format!("update failed: {err}"),
            );
            // 이 업데이트를 위해 멈춘 상주 감시기는 되살린다: 트레이에서 시작한
            // 설치가 실패해도 차단이 꺼진 채 남지 않게 한다.
            let resumed = watcher_stopped && relaunch_resident();
            if watcher_stopped && !resumed {
                eprintln!("hint: 상주 감시기를 멈췄습니다. 앱을 다시 실행해 차단을 이어가세요");
            }
            notify_without_console(&format!(
                "업데이트 실패: {err}{}",
                if resumed {
                    "\n이전 버전의 다시 시작을 요청했습니다."
                } else {
                    ""
                }
            ));
            exit_code_for(4);
        }
    }
}

/// 업데이트 실패 뒤 이전 버전 상주를 다시 띄운다. 인자 없는 기본 실행이므로
/// 저장된 차단 의도로 시작한다. 성공하면 `true`.
fn relaunch_resident() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut command = std::process::Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0000_0008); // DETACHED_PROCESS
    }
    // 이 프로세스가 단일 인스턴스 뮤텍스를 쥐고 있으므로, 자식은 이 프로세스가
    // 끝난 뒤에야 뮤텍스를 얻는다. 잠시 기다렸다가 다시 시도하게 한다.
    command
        .arg("--tray")
        .env(RESUME_DELAY_ENV, "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

/// 업데이트 실패로 다시 띄운 상주가 부모 종료를 기다리게 하는 표식.
pub const RESUME_DELAY_ENV: &str = "QT6ADB_RESUME_AFTER_UPDATE";

/// 콘솔 없이 실행됐으면(트레이 [업데이트 설치]) 결과를 메시지 박스로 알린다.
fn notify_without_console(message: &str) {
    #[cfg(windows)]
    if !crate::runtime::ensure_console() {
        qt6_win32::show_message_box("카카오톡 Qt6 광고 차단기", message, true);
    }
    #[cfg(not(windows))]
    let _ = message;
}

/// 교체 전 단일 인스턴스 확보. 상주 감시기(트레이)가 실행 중이면 복원 후
/// 종료를 요청하고 기다린다. 업데이트 헬퍼가 교체 뒤 앱을 다시 실행하므로
/// 상주는 새 버전으로 이어진다. 반환값: 실행 중이던 감시기를 멈췄는가.
fn acquire_instance_for_update() -> Result<bool, String> {
    #[cfg(windows)]
    {
        use crate::runtime::instance::{StopOutcome, stop_running_watcher};
        match stop_running_watcher(super::stop::STOP_WAIT, true) {
            Ok(StopOutcome::NotRunning { reflow_pending }) => {
                if reflow_pending {
                    eprintln!("update: 이전 레이아웃의 복원을 확인하지 못했습니다");
                }
                Ok(false)
            }
            Ok(StopOutcome::Stopped { restored }) => {
                if !restored {
                    // 교체는 계속한다: 새 버전 상주가 시작 시 잔재를 감지·정리한다.
                    eprintln!("update: 상주 감시기가 종료했지만 복원을 확인하지 못했습니다");
                    qt6_app::log::log_event(
                        &config::runtime_paths().log_file,
                        "update: watcher stopped without confirmed restore",
                    );
                } else {
                    println!(
                        "update: 상주 감시기를 복원·종료했습니다 (업데이트 후 다시 시작됩니다)"
                    );
                }
                Ok(true)
            }
            Ok(StopOutcome::TimedOut { withdrawn: true }) => Err(
                "상주 감시기가 응답하지 않아 업데이트를 취소했습니다. 차단은 계속됩니다. 열려 있는 확인 창을 닫거나 트레이 [복원 후 종료] 후 다시 시도하세요"
                    .into(),
            ),
            Ok(StopOutcome::TimedOut { withdrawn: false }) => Err(
                "상주 감시기의 종료를 확인하지 못해 업데이트를 취소했습니다. 트레이 아이콘이 사라졌으면 앱을 다시 실행하세요"
                    .into(),
            ),
            Err(error) => Err(format!("상주 감시기 중지 요청 실패: {error}")),
        }
    }
    #[cfg(not(windows))]
    {
        crate::runtime::guard_single_instance();
        Ok(false)
    }
}
