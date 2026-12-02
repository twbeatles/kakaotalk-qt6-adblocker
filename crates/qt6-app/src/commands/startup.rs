//! 시작프로그램 명령 (SRP: 로그인 자동 시작 등록만 담당).

use std::path::PathBuf;

use crate::cli::Cli;
use crate::runtime::exit_code_for;

/// 로그인 자동 시작 등록 명령줄을 만든다.
///
/// 차단 의도는 명령줄에 넣지 않는다: 트레이 상주는 시작할 때 설정 파일의
/// 영속 의도(`blocking_enabled`)를 따른다. 명령줄에 모드를 고정하면 등록 뒤
/// [차단 켜기/끄기]가 재부팅에 반영되지 않는다.
pub fn startup_command_line() -> String {
    let exe =
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kakaotalk-qt6-adblocker.exe"));
    format!("\"{}\" --tray", exe.display())
}

/// 구버전이 모드를 명령줄에 고정해 등록한 항목인가 (`--tray --shadow`).
pub fn is_legacy_mode_command(command: &str) -> bool {
    let command = command.trim_start();
    let arguments = if let Some(quoted) = command.strip_prefix('"') {
        quoted.split_once('"').map(|(_, args)| args)
    } else {
        command.find(char::is_whitespace).map(|end| &command[end..])
    };
    let Some(arguments) = arguments else {
        return false;
    };
    if !arguments.starts_with(char::is_whitespace) {
        return false;
    }
    let mut arguments = arguments.split_whitespace();
    arguments.next() == Some("--tray")
        && arguments.next() == Some("--shadow")
        && arguments.next().is_none()
}

/// 트레이 상주의 차단 의도를 영속 저장한다.
pub fn persist_blocking_intent(enabled: bool) -> std::io::Result<()> {
    persist_blocking_intent_to(&qt6_app::config::runtime_paths(), enabled)
}

/// [`persist_blocking_intent`]의 경로 주입판 (상주 세션·테스트용).
pub fn persist_blocking_intent_to(
    paths: &qt6_app::config::RuntimePaths,
    enabled: bool,
) -> std::io::Result<()> {
    use qt6_app::settings::AppSettings;
    let edit = |settings: &mut AppSettings| settings.blocking_enabled = enabled;
    #[cfg(all(test, windows))]
    return AppSettings::update_with_named_mutex(
        &paths.settings_file,
        &format!(
            "Local\\qt6adb-round-fixture-{}",
            paths.appdata_dir.file_name().unwrap().to_string_lossy()
        ),
        edit,
    );
    #[cfg(not(all(test, windows)))]
    AppSettings::update(&paths.settings_file, edit)
}

/// 구버전 등록(`--tray --shadow`) 이전: 명령줄에 고정된 관찰 모드를 영속
/// 의도(꺼짐)로 옮기고 등록은 모드 없는 명령줄로 다시 쓴다. 사용자가 고른
/// 결과(재부팅 시 관찰)는 그대로 유지되고, 이후 토글이 재부팅에 반영된다.
/// 이 실행 파일의 등록일 때만 손댄다. 옮겼으면 `true`.
#[cfg(windows)]
pub fn migrate_legacy_startup_mode() -> bool {
    let Some(command) = qt6_win32::get_run_command() else {
        return false;
    };
    if !is_legacy_mode_command(&command)
        || !matches!(
            qt6_win32::startup_state_for_current_exe(),
            qt6_win32::StartupState::Current
        )
    {
        return false;
    }
    if persist_blocking_intent(false).is_err() {
        return false;
    }
    let migrated = qt6_win32::set_run_command(&startup_command_line());
    qt6_app::log::log_event(
        &qt6_app::config::runtime_paths().log_file,
        if migrated {
            "startup migrated (mode moved to settings: blocking off)"
        } else {
            "startup migration failed (run entry not rewritten)"
        },
    );
    migrated
}

/// 로그인 자동 시작을 등록한다. 성공 시 등록된 명령줄을 돌려준다.
/// CLI·트레이 메뉴가 공유하는 단일 진입점이다.
pub fn register_login_startup() -> Result<String, String> {
    #[cfg(not(windows))]
    {
        return Err("startup registration requires Windows (Win32)".to_string());
    }
    #[cfg(windows)]
    register_login_startup_with_mode(false)
}

#[cfg(windows)]
fn register_login_startup_with_mode(observe_only: bool) -> Result<String, String> {
    use qt6_app::settings::AppSettings;
    let paths = qt6_app::config::runtime_paths();
    let command = startup_command_line();
    AppSettings::try_update(&paths.settings_file, |settings| {
        change_startup_settings(settings, true, observe_only, || {
            qt6_win32::set_run_command(&command) && qt6_win32::ensure_startup_approved_enabled()
        })
    })
    .map_err(|error| format!("시작프로그램 등록을 완료하지 못했습니다: {error}"))?;
    qt6_app::log::log_event(&paths.log_file, "startup registered (tray)");
    Ok(command)
}

#[cfg(windows)]
fn change_startup_settings(
    settings: &mut qt6_app::settings::AppSettings,
    enabled: bool,
    observe_only: bool,
    change_registration: impl FnOnce() -> bool,
) -> std::io::Result<()> {
    if !change_registration() {
        return Err(std::io::Error::other("시작프로그램 레지스트리 변경 실패"));
    }
    settings.watch_on_startup = enabled;
    if observe_only {
        settings.blocking_enabled = false;
    }
    Ok(())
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
        AppSettings::try_update(&paths.settings_file, |settings| {
            change_startup_settings(settings, false, false, qt6_win32::delete_run_command)
        })
        .map_err(|error| format!("시작프로그램 해제를 완료하지 못했습니다: {error}"))
    }
}

/// 현재 로그인 자동 시작 실효 상태.
///
/// `Run` 값 존재가 아니라 "이 실행 파일이 재부팅에 실행되는가"를 본다.
/// 폴더 이동·재다운로드로 등록 경로가 죽은 경우(Stale)나 작업 관리자에서
/// 꺼진 경우(Disabled)는 미등록으로 취급해 UI가 거짓 체크를 보이지 않게
/// 하고, 다음 토글·자가 복구가 고치도록 한다.
#[cfg(windows)]
pub fn login_startup_state() -> qt6_win32::StartupState {
    qt6_win32::startup_state_for_current_exe()
}

/// 현재 로그인 자동 시작 등록 여부 (실효 상태가 `Current`일 때만 참).
pub fn login_startup_registered() -> bool {
    #[cfg(windows)]
    {
        matches!(login_startup_state(), qt6_win32::StartupState::Current)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 상주 시작 시 자가 복구: 사용자가 자동 시작을 켜 둔 상태인데 등록이
/// 깨졌으면(Missing·Stale) 이번 실행 경로로 다시 등록한다.
///
/// 작업 관리자에서 끈 경우(Disabled)는 외부 의도로 보고 손대지 않는다.
/// 복구했으면 등록 명령줄을 돌려준다.
#[cfg(windows)]
pub fn heal_login_startup_if_wanted() -> Option<String> {
    use qt6_app::config::runtime_paths;
    use qt6_app::log::log_event;
    use qt6_app::settings::AppSettings;
    use qt6_win32::StartupState;

    let paths = runtime_paths();
    let settings = AppSettings::load(&paths.settings_file);
    if !settings.watch_on_startup {
        return None;
    }
    match qt6_win32::startup_state_for_current_exe() {
        StartupState::Current | StartupState::Disabled => None,
        StartupState::Missing | StartupState::Stale => match register_login_startup() {
            Ok(command) => {
                log_event(&paths.log_file, "startup healed (stale -> current)");
                Some(command)
            }
            Err(error) => {
                log_event(&paths.log_file, &format!("startup heal failed: {error}"));
                None
            }
        },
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
            // 일반 등록은 현재 차단 설정을 유지한다.
            match register_login_startup_with_mode(cli.shadow) {
                Ok(command) => println!("startup: registered: {command}"),
                Err(error) => {
                    eprintln!("error: {error}");
                    exit_code_for(5);
                }
            }
            return;
        }
        println!("{}", qt6_win32::startup_status_line());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_command_line_never_pins_a_mode() {
        // 등록된 명령줄은 항상 트레이 상주로 부팅하고, 차단 의도는 설정이
        // 정한다 (명령줄에 고정하면 이후 토글이 재부팅에 반영되지 않는다).
        let command = startup_command_line();
        assert!(command.contains("--tray"), "{command}");
        assert!(!command.contains("--shadow"), "{command}");
        assert!(!is_legacy_mode_command(&command), "{command}");
        assert!(command.starts_with('"'), "{command}");
    }

    #[test]
    fn legacy_shadow_registration_is_detected() {
        assert!(is_legacy_mode_command(
            r#""C:\Tools\kakaotalk-qt6-adblocker.exe" --tray --shadow"#
        ));
        assert!(!is_legacy_mode_command(
            r#""C:\Tools\kakaotalk-qt6-adblocker.exe" --tray"#
        ));
        // 경로 일부가 비슷해도 인자 단위로만 본다.
        assert!(!is_legacy_mode_command(
            r#""C:\--shadow-dir\kakaotalk-qt6-adblocker.exe" --tray"#
        ));
        assert!(!is_legacy_mode_command(
            r#""C:\folder --shadow portable\app.exe" --tray"#
        ));
        assert!(!is_legacy_mode_command(
            r#""C:\Tools\app.exe" --tray --profile "custom --shadow test.json""#
        ));
        assert!(is_legacy_mode_command(r"C:\Tools\app.exe --tray --shadow"));
    }

    #[cfg(windows)]
    #[test]
    fn registration_preserves_blocking_unless_shadow_is_requested_and_preserves_intent_on_failure()
    {
        use qt6_app::settings::AppSettings;
        let mut settings = AppSettings {
            blocking_enabled: false,
            ..AppSettings::default()
        };
        change_startup_settings(&mut settings, true, false, || true).unwrap();
        assert!(settings.watch_on_startup);
        assert!(!settings.blocking_enabled);
        change_startup_settings(&mut settings, false, false, || true).unwrap();
        assert!(!settings.watch_on_startup);
        assert!(!settings.blocking_enabled);
        settings.blocking_enabled = true;
        assert!(change_startup_settings(&mut settings, true, true, || false).is_err());
        assert!(!settings.watch_on_startup);
        assert!(settings.blocking_enabled);
        change_startup_settings(&mut settings, true, true, || true).unwrap();
        assert!(settings.watch_on_startup);
        assert!(!settings.blocking_enabled);
    }
}
