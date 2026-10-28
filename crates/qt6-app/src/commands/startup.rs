//! 시작프로그램 명령 (SRP: 로그인 자동 시작 등록만 담당).

use std::path::PathBuf;

use crate::cli::Cli;
use crate::runtime::exit_code_for;

pub fn run_startup(cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = cli;
        eprintln!("error: startup registration requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_app::settings::AppSettings;
        let paths = qt6_app::config::runtime_paths();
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
