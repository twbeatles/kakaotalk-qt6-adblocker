//! 업데이트 명령 (SRP: 확인·스테이징만 담당).

use crate::cli::Cli;
use crate::runtime::{exit_code_for, guard_single_instance};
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
