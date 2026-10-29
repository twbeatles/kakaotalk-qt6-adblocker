//! 시작프로그램 명령 (SRP: 로그인 자동 시작 등록만 담당).

use std::path::PathBuf;

use crate::cli::Cli;
use crate::runtime::exit_code_for;

/// 로그인 자동 시작 등록 명령줄을 만든다.
/// 기본 트레이 실행은 광고 영역 정리, shadow=true면 관찰만 한다.
pub fn startup_command_line(shadow: bool) -> String {
    let exe =
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kakaotalk-qt6-adblocker.exe"));
    format!(
        "\"{}\" --tray{}",
        exe.display(),
        if shadow { " --shadow" } else { "" }
    )
}

/// 로그인 자동 시작을 등록한다. 성공 시 등록된 명령줄을 돌려준다.
/// CLI·트레이 메뉴가 공유하는 단일 진입점이다.
pub fn register_login_startup(shadow: bool) -> Result<String, String> {
    #[cfg(not(windows))]
    {
        let _ = shadow;
        return Err("startup registration requires Windows (Win32)".to_string());
    }
    #[cfg(windows)]
    {
        use qt6_app::settings::AppSettings;
        let paths = qt6_app::config::runtime_paths();
        let command = startup_command_line(shadow);
        if qt6_win32::set_run_command(&command) && qt6_win32::ensure_startup_approved_enabled() {
            let mut s = AppSettings::load(&paths.settings_file);
            s.watch_on_startup = true;
            let _ = s.save(&paths.settings_file);
            qt6_app::log::log_event(&paths.log_file, "startup registered (tray; selected mode)");
            Ok(command)
        } else {
            Err("failed to write startup entry".to_string())
        }
    }
}

/// 로그인 자동 시작을 해제한다.
pub fn unregister_login_startup() -> Result<(), String> {
    #[cfg(not(windows))]
    {
        return Err("startup registration requires Windows (Win32)".to_string());
    }
    #[cfg(windows)]
    {
        use qt6_app::settings::AppSettings;
        let paths = qt6_app::config::runtime_paths();
        if qt6_win32::delete_run_command() {
            let mut s = AppSettings::load(&paths.settings_file);
            s.watch_on_startup = false;
            let _ = s.save(&paths.settings_file);
            Ok(())
        } else {
            Err("failed to remove startup entry".to_string())
        }
    }
}

/// 현재 로그인 자동 시작 등록 여부.
pub fn login_startup_registered() -> bool {
    #[cfg(windows)]
    {
        qt6_win32::get_run_command().is_some()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn run_startup(cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = cli;
        eprintln!("error: startup registration requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        if cli.unregister_startup {
            match unregister_login_startup() {
                Ok(()) => println!("startup: unregistered"),
                Err(error) => {
                    eprintln!("error: {error}");
                    exit_code_for(5);
                }
            }
            return;
        }
        if cli.register_startup {
            match register_login_startup(cli.shadow) {
                Ok(command) => println!("startup: registered: {command}"),
                Err(error) => {
                    eprintln!("error: {error}");
                    exit_code_for(5);
                }
            }
            return;
        }
        let registered = qt6_win32::get_run_command();
        match &registered {
            Some(cmd) => println!("startup: registered: {cmd}"),
            None => println!("startup: not registered"),
        }
        // 기록용 설정 사본을 실제 등록 상태(레지스트리)에 맞춘다.
        let paths = qt6_app::config::runtime_paths();
        let mut settings = qt6_app::settings::AppSettings::load(&paths.settings_file);
        if settings.watch_on_startup != registered.is_some() {
            settings.watch_on_startup = registered.is_some();
            let _ = settings.save(&paths.settings_file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_command_line_selects_tray_mode() {
        // 등록된 명령줄은 항상 트레이 상주로 부팅한다.
        let plain = startup_command_line(false);
        assert!(plain.contains("--tray"), "{plain}");
        assert!(!plain.contains("--shadow"), "{plain}");
        assert!(plain.starts_with('"'), "{plain}");

        let shadow = startup_command_line(true);
        assert!(shadow.contains("--tray"), "{shadow}");
        assert!(shadow.contains("--shadow"), "{shadow}");
    }
}
