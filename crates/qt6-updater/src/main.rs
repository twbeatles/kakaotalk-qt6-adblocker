//! 헬퍼 실행 파일 (참조 저장소 `kakao-updater/src/main.rs` 이식).
//!
//! 원본: `D:\twbeatles-repos\kakaotalk-pc-adblock-py`
//! (커밋 `87e697f`, MIT)
//! 변경점: 바이너리명 `kakaotalk-qt6-adblocker.exe`, 프로토콜 토큰·환경변수 독립명.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clap::Parser;
use qt6_updater::{
    discard_replacement, relaunch_previous, should_relaunch_previous, update_executable_with,
    UpdateOptions,
};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "qt6-updater", about = "kakaotalk-qt6-adblocker updater helper")]
struct Cli {
    /// 파일·프로세스를 건드리지 않고 호환 토큰만 출력한다.
    #[arg(long)]
    protocol_version: bool,
    /// 백업을 복원한다. 기본값은 헬퍼 옆의 앱.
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

    /// 재실행 앱에 전달할 인자. 반복 지정 가능.
    #[arg(long = "relaunch-arg")]
    relaunch_arg: Vec<String>,

    /// 교체 직전 재검증할 스테이징 파일 SHA-256.
    #[arg(long)]
    sha256: Option<String>,

    /// 앱이 인계한 업데이트 락 파일. 교체 완료/실패 확정 시 지운다.
    #[arg(long)]
    lock_file: Option<PathBuf>,
}

fn show_error_dialog(message: &str) {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let text = HSTRING::from(message);
        let title = HSTRING::from("업데이트 실패");
        unsafe {
            let _ = MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("Update Error: {message}");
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
    if args.recover {
        let result =
            qt6_updater::wait_for_process_exit(args.pid, Duration::from_secs(args.timeout_secs))
                .and_then(|()| qt6_updater::restore_previous_version(&current));
        if let Err(err) = result {
            show_error_dialog(&format!(
                "{err}\n차단기를 종료한 뒤 다시 시도하세요. 백업은 보존됩니다."
            ));
            std::process::exit(1);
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

    let lock_file = args.lock_file.clone();
    let result = update_executable_with(
        &current,
        replacement,
        args.pid,
        Duration::from_secs(args.timeout_secs),
        &UpdateOptions {
            relaunch,
            relaunch_args: args.relaunch_arg.clone(),
            expected_sha256: args.sha256.clone(),
            readiness_timeout: args.sha256.as_ref().map(|_| Duration::from_secs(60)),
        },
    );
    // 락 해제: 성공·실패 모두 다음 업데이트가 진행할 수 있게 한다.
    if let Some(lock) = &lock_file {
        let _ = std::fs::remove_file(lock);
    }
    match result {
        Ok(()) => {}
        Err(err) => {
            let relaunch_ok = if should_relaunch_previous(&err) {
                relaunch_previous(&current, &args.relaunch_arg)
            } else {
                // 대기 시간 초과: 앱이 살아있으므로 복사본을 띄우지 않는다.
                true
            };
            discard_replacement(replacement);
            show_error_dialog(&format!(
                "{err}\n차단기를 종료한 뒤 다시 시도하세요. 백업은 보존됩니다."
            ));
            if !relaunch_ok {
                std::process::exit(1);
            }
            std::process::exit(1);
        }
    }
}
