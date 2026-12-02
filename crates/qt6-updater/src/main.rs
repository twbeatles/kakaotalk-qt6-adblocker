//! Helper executable.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clap::Parser;
use qt6_updater::{
    UpdateOptions, backup_path_for, discard_replacement, relaunch_previous,
    should_relaunch_previous, update_executable_with,
};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "qt6-updater", about = "kakaotalk-qt6-adblocker updater helper")]
struct Cli {
    #[arg(long)]
    protocol_version: bool,
    #[arg(long, conflicts_with = "replacement")]
    recover: bool,
    #[arg(long, default_value_t = 0)]
    pid: u32,

    #[arg(long, required_unless_present_any = ["recover", "protocol_version"])]
    current: Option<PathBuf>,

    #[arg(long, required_unless_present_any = ["recover", "protocol_version"])]
    replacement: Option<PathBuf>,

    #[arg(long, default_value_t = 30)]
    timeout_secs: u64,

    #[arg(long, default_value_t = false)]
    no_relaunch: bool,

    #[arg(long = "relaunch-arg")]
    relaunch_arg: Vec<String>,

    #[arg(long, required_unless_present_any = ["recover", "protocol_version"])]
    sha256: Option<String>,

    #[arg(long)]
    inherited_update_lock: bool,
}

fn show_dialog(message: &str, is_error: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW,
        };
        use windows::core::HSTRING;
        let text = HSTRING::from(message);
        let title = HSTRING::from(if is_error {
            "업데이트 실패"
        } else {
            "업데이트 알림"
        });
        let icon = if is_error {
            MB_ICONERROR
        } else {
            MB_ICONINFORMATION
        };
        unsafe {
            let _ = MessageBoxW(None, &text, &title, MB_OK | icon);
        }
    }
    #[cfg(not(windows))]
    {
        if is_error {
            eprintln!("Update Error: {message}");
        } else {
            eprintln!("Update Info: {message}");
        }
    }
}

fn show_error_dialog(message: &str) {
    show_dialog(message, true);
}

/// Recovery entry: distinguish "nothing to recover" from a real lock failure.
///
/// `usable backup missing` means the install directory has no `.exe.old`
/// backup. That is the normal state after a successful update (backup is
/// cleaned up) or before any update, so telling the user to close the
/// blocker is misleading. Only lock-related failures get that hint.
fn handle_recover_error(err: qt6_updater::HelperError, current: &std::path::Path) {
    eprintln!("recover failed: {err} (current={})", current.display());
    if err.is_missing_backup() {
        show_dialog(
            &format!(
                "복구할 백업이 없습니다.\n현재 설치된 파일은 그대로 있습니다.\n({err})\n업데이트가 이미 완료되었거나 아직 업데이트한 적이 없으면 정상입니다."
            ),
            false,
        );
    } else if err.is_lock_related() {
        show_error_dialog(&format!(
            "{err}\n차단기를 종료한 뒤 다시 시도하세요. 백업은 보존됩니다."
        ));
    } else {
        show_error_dialog(&format!("{err}"));
    }
    std::process::exit(1);
}

fn update_error_message(err: &qt6_updater::HelperError) -> String {
    if err.is_missing_backup() {
        format!("{err}\n현재 설치는 그대로 있습니다.")
    } else if err.is_lock_related() {
        format!("{err}\n차단기를 종료한 뒤 다시 시도하세요. 백업은 보존됩니다.")
    } else {
        format!("{err}")
    }
}

fn main() {
    let mut raw: Vec<_> = std::env::args_os().collect();
    if raw.len() == 1 {
        raw.push("--recover".into());
    }
    let args = Cli::parse_from(raw);
    if args.protocol_version {
        println!("{}", qt6_updater::HELPER_PROTOCOL);
        return;
    }
    let current = args.current.clone().unwrap_or_else(|| {
        std::env::current_exe()
            .expect("helper path")
            .with_file_name("kakaotalk-qt6-adblocker.exe")
    });
    let lock = if args.inherited_update_lock {
        qt6_updater::verify_inherited_install_lock(&current).map(|()| None)
    } else {
        qt6_updater::acquire_install_lock(&current).map(Some)
    };
    let _lock = match lock {
        Ok(lock) => lock,
        Err(error) => {
            show_error_dialog(&format!("업데이트 락을 확보하지 못했습니다: {error}"));
            std::process::exit(1);
        }
    };
    if args.recover {
        let result =
            qt6_updater::wait_for_process_exit(args.pid, Duration::from_secs(args.timeout_secs))
                .and_then(|()| qt6_updater::restore_previous_version(&current));
        if let Err(err) = result {
            handle_recover_error(err, &current);
        }
        if !args.no_relaunch && !relaunch_previous(&current, &args.relaunch_arg) {
            show_error_dialog("이전 버전을 복원했지만 실행하지 못했습니다. 백업은 보존됩니다.");
            std::process::exit(1);
        }
        return;
    }
    let replacement = args
        .replacement
        .as_ref()
        .expect("clap requires replacement");
    let relaunch = !args.no_relaunch;

    let result = update_executable_with(
        &current,
        replacement,
        args.pid,
        Duration::from_secs(args.timeout_secs),
        &UpdateOptions {
            relaunch,
            relaunch_args: args.relaunch_arg.clone(),
            expected_sha256: args.sha256.clone(),
            readiness_timeout: Some(Duration::from_secs(60)),
        },
    );
    match result {
        Ok(()) => {}
        Err(err) => {
            // 대기 시간 초과라도 대상이 이미 죽었으면 일반 실패와 같이 취급한다.
            // 부모 종료 직후라 타이밍상 타임아웃이 날 수 있으며, 이 경우 상주
            // 감시기를 멈춘 채 남기지 않으려면 이전 버전 재시작이 필요하다.
            let target_gone = matches!(&err, qt6_updater::HelperError::WaitTimeout(pid)
                if !qt6_updater::is_process_alive(*pid));
            let installation_confirmed =
                qt6_updater::has_pending_install(&current).is_ok_and(|pending| !pending);
            let relaunch_ok = if relaunch
                && installation_confirmed
                && (should_relaunch_previous(&err) || target_gone)
            {
                relaunch_previous(&current, &args.relaunch_arg)
            } else {
                true
            };
            // Malformed manual invocation must never delete the installed
            // image by treating it as a failed download.
            let replacement_is_installed = replacement.canonicalize().ok()
                == current.canonicalize().ok()
                || replacement.canonicalize().ok() == backup_path_for(&current).canonicalize().ok();
            if !replacement_is_installed {
                discard_replacement(replacement);
            } else {
                eprintln!(
                    "update: not discarding replacement because it resolves to the installed image"
                );
            }
            eprintln!("update failed: {err} (relaunch_ok={relaunch_ok})");
            show_error_dialog(&update_error_message(&err));
            if !relaunch_ok {
                std::process::exit(1);
            }
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_args() -> Vec<&'static str> {
        vec![
            "qt6-updater",
            "--pid",
            "1",
            "--current",
            "c.exe",
            "--replacement",
            "n.exe",
        ]
    }

    #[test]
    fn install_requires_sha256() {
        // 설치 경로는 --sha256 없이 파싱 거부된다 (미검증 설치 방지).
        let no_hash = base_args();
        assert!(Cli::try_parse_from(no_hash.clone()).is_err());
        let hash = "ab".repeat(32);
        let mut with_hash = no_hash;
        with_hash.extend(["--sha256", hash.as_str()]);
        let cli = Cli::try_parse_from(with_hash).expect("sha256 present");
        assert!(cli.sha256.is_some());
    }

    #[test]
    fn recover_and_protocol_version_need_no_sha256() {
        // 복구·프로토콜 조회는 해시 없이도 동작해야 한다.
        assert!(Cli::try_parse_from(["qt6-updater", "--recover", "--pid", "1"]).is_ok());
        assert!(Cli::try_parse_from(["qt6-updater", "--protocol-version"]).is_ok());
    }
}
