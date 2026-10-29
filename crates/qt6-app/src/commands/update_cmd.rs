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
    if !update::try_begin_update() {
        eprintln!("error: another update is already in progress");
        exit_code_for(6);
    }
    let mut watcher_stopped = false;
    let result = (|| {
        // 새 버전이 있을 때만 상주 감시기를 멈춘다: 최신이면 아무것도 끄지 않는다.
        let manifest = update::check_for_update()?;
        watcher_stopped = acquire_instance_for_update();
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
            if watcher_stopped {
                eprintln!("hint: 상주 감시기를 멈췄습니다. 앱을 다시 실행해 차단을 이어가세요");
            }
            exit_code_for(4);
        }
    }
}

/// 교체 전 단일 인스턴스 확보. 상주 감시기(트레이)가 실행 중이면 복원 후
/// 종료를 요청하고 기다린다. 업데이트 헬퍼가 교체 뒤 앱을 다시 실행하므로
/// 상주는 새 버전으로 이어진다. 반환값: 실행 중이던 감시기를 멈췄는가.
fn acquire_instance_for_update() -> bool {
    #[cfg(windows)]
    {
        use crate::runtime::instance::{StopOutcome, stop_running_watcher};
        match stop_running_watcher(super::stop::STOP_WAIT, true) {
            Ok(StopOutcome::NotRunning) => false,
            Ok(StopOutcome::Stopped) => {
                println!("update: 상주 감시기를 복원·종료했습니다 (업데이트 후 다시 시작됩니다)");
                true
            }
            Ok(StopOutcome::TimedOut) => {
                eprintln!(
                    "error: 상주 감시기가 종료되지 않았습니다. 트레이 [복원 후 종료] 후 다시 실행하세요"
                );
                exit_code_for(6);
            }
            Err(error) => {
                eprintln!("error: 상주 감시기 중지 요청 실패: {error}");
                exit_code_for(6);
            }
        }
    }
    #[cfg(not(windows))]
    {
        crate::runtime::guard_single_instance();
        false
    }
}
