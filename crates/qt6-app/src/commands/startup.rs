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

/// 자동 실행 경로가 쉽게 끊기는 위치(다운로드·임시 폴더)에서 실행 중일 때의 안내.
pub const VOLATILE_LOCATION_HINT: &str = "다운로드·임시 폴더에서 실행 중입니다. 폴더를 정리하면 자동 실행이 끊기니 C:\\Tools 같은 고정 폴더로 옮긴 뒤 다시 실행하세요";

/// `exe`가 `roots` 중 하나의 아래에 있는가 (대소문자 무시, 경로 구성요소 단위).
pub fn is_under_any(exe: &std::path::Path, roots: &[PathBuf]) -> bool {
    let lower = |p: &std::path::Path| -> Vec<String> {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect()
    };
    let exe = lower(exe);
    roots.iter().any(|root| {
        let root = lower(root);
        !root.is_empty() && exe.len() > root.len() && exe.starts_with(&root)
    })
}

/// 현재 실행 파일이 다운로드·임시 폴더 아래에 있으면 안내 문구를 돌려준다 (UX-015).
pub fn volatile_location_hint() -> Option<&'static str> {
    let exe = std::env::current_exe().ok()?;
    let mut roots: Vec<PathBuf> = ["TEMP", "TMP"]
        .iter()
        .filter_map(|key| std::env::var_os(key).map(PathBuf::from))
        .collect();
    #[cfg(windows)]
    roots.extend(qt6_win32::known_downloads_dir());
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        roots.push(PathBuf::from(profile).join("Downloads"));
    }
    is_under_any(&exe, &roots).then_some(VOLATILE_LOCATION_HINT)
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

/// Persist the watcher's blocking preference after reconciling interrupted startup changes.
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
    #[cfg(all(windows, not(test)))]
    return AppSettings::with_lock(&paths.settings_file, || {
        recover_pending(
            &paths.settings_file,
            qt6_win32::startup::restore_startup_registration,
        )?;
        let mut settings = AppSettings::load(&paths.settings_file)?;
        edit(&mut settings);
        settings.save(&paths.settings_file)
    });
    #[cfg(not(windows))]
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
    let replacement = startup_command_line();
    let migrated = change_startup(
        |settings| settings.blocking_enabled = false,
        || qt6_win32::set_run_command(&replacement),
    )
    .is_ok();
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
    let command = startup_command_line();
    change_startup(
        |settings| {
            settings.watch_on_startup = true;
            if observe_only {
                settings.blocking_enabled = false;
            }
        },
        || qt6_win32::set_run_command(&command),
    )
    .map_err(|error| startup_change_error("등록", &error))?;
    qt6_app::log::log_event(
        &qt6_app::config::runtime_paths().log_file,
        "startup registered (tray)",
    );
    Ok(command)
}

/// 상주가 설정을 쥐고 있어 실패했으면 바로 쓸 수 있는 방법을 함께 알린다.
#[cfg(windows)]
fn startup_change_error(action: &str, error: &std::io::Error) -> String {
    let hint = if error.kind() == std::io::ErrorKind::WouldBlock {
        ". 차단기가 실행 중이면 트레이 메뉴에서 자동 시작을 바꾸거나 `--stop` 후 다시 실행하세요"
    } else {
        ""
    };
    format!("시작프로그램 {action}을 완료하지 못했습니다: {error}{hint}")
}

#[cfg(windows)]
#[derive(serde::Serialize, serde::Deserialize)]
struct PendingStartupChange {
    registry: qt6_win32::startup::StartupRegistration,
    settings: Option<qt6_app::settings::AppSettings>,
}

#[cfg(windows)]
fn pending_startup_path(settings: &std::path::Path) -> std::path::PathBuf {
    settings.with_extension("startup-pending.json")
}

#[cfg(windows)]
fn recover_pending(
    path: &std::path::Path,
    restore: impl FnOnce(&qt6_win32::startup::StartupRegistration) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let pending_path = pending_startup_path(path);
    let bytes = match std::fs::read(&pending_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    // 손상된 기록으로는 되돌릴 수 없다. 격리하지 않으면 설정 읽기와 저장이
    // 계속 실패하므로, 이번 한 번만 오류로 알리고 다음부터 진행하게 한다.
    let pending: PendingStartupChange = match serde_json::from_slice(&bytes) {
        Ok(pending) => pending,
        Err(_) => {
            qt6_app::settings::quarantine_corrupt(&pending_path)?;
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "중단된 시작프로그램 변경 기록이 손상되어 격리했습니다",
            ));
        }
    };
    restore(&pending.registry)?;
    match pending.settings {
        Some(settings) => settings.save(path)?,
        None => match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        },
    }
    std::fs::remove_file(pending_path)
}

#[cfg(windows)]
pub fn read_startup_settings() -> std::io::Result<qt6_app::settings::AppSettings> {
    use qt6_app::settings::AppSettings;
    let path = qt6_app::config::runtime_paths().settings_file;
    AppSettings::with_lock(&path, || {
        recover_pending(&path, qt6_win32::startup::restore_startup_registration)?;
        AppSettings::load(&path)
    })
}

#[cfg(windows)]
fn change_startup(
    edit: impl FnOnce(&mut qt6_app::settings::AppSettings),
    change_registration: impl FnOnce() -> bool,
) -> std::io::Result<()> {
    use qt6_app::settings::AppSettings;
    let path = qt6_app::config::runtime_paths().settings_file;
    AppSettings::with_lock(&path, || {
        apply_startup_change(
            &path,
            edit,
            qt6_win32::startup::snapshot_startup_registration,
            change_registration,
            qt6_win32::startup::restore_startup_registration,
            |settings| settings.save(&path),
        )
    })
}

#[cfg(windows)]
fn apply_startup_change(
    path: &std::path::Path,
    edit: impl FnOnce(&mut qt6_app::settings::AppSettings),
    snapshot: impl FnOnce() -> std::io::Result<qt6_win32::startup::StartupRegistration>,
    change_registration: impl FnOnce() -> bool,
    restore: impl Fn(&qt6_win32::startup::StartupRegistration) -> std::io::Result<()>,
    save: impl FnOnce(&qt6_app::settings::AppSettings) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use qt6_app::settings::{AppSettings, save_json};
    recover_pending(path, &restore)?;
    let previous = AppSettings::load_existing(path)?;
    let mut desired = match &previous {
        Some(settings) => settings.clone(),
        None => AppSettings::missing_defaults(path),
    };
    edit(&mut desired);
    let pending = pending_startup_path(path);
    save_json(
        &pending,
        &PendingStartupChange {
            registry: snapshot()?,
            settings: previous,
        },
    )?;
    let result = if change_registration() {
        save(&desired).and_then(|()| std::fs::remove_file(&pending))
    } else {
        Err(std::io::Error::other("시작프로그램 레지스트리 변경 실패"))
    };
    if let Err(error) = result {
        return match recover_pending(path, restore) {
            Ok(()) => Err(error),
            Err(rollback) => Err(std::io::Error::other(format!(
                "{error}. 이전 등록 복구는 다음 실행에서 다시 시도합니다: {rollback}"
            ))),
        };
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
        change_startup(
            |settings| settings.watch_on_startup = false,
            qt6_win32::delete_run_command,
        )
        .map_err(|error| startup_change_error("해제", &error))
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
    use qt6_win32::StartupState;

    let paths = runtime_paths();
    let settings = read_startup_settings().ok()?;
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
                Ok(command) => {
                    println!("startup: registered: {command}");
                    if let Some(hint) = volatile_location_hint() {
                        eprintln!("hint: {hint}");
                    }
                }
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
    fn volatile_location_matches_by_component_ignoring_case() {
        let roots = vec![
            PathBuf::from(r"D:\Profiles\me\Downloads"),
            PathBuf::from(r"C:\Temp"),
        ];
        assert!(is_under_any(
            std::path::Path::new(r"d:\profiles\ME\downloads\kakao\app.exe"),
            &roots
        ));
        assert!(is_under_any(
            std::path::Path::new(r"C:\Temp\app.exe"),
            &roots
        ));
        // 이름만 비슷한 형제 폴더는 해당하지 않는다.
        assert!(!is_under_any(
            std::path::Path::new(r"D:\Profiles\me\Downloads2\app.exe"),
            &roots
        ));
        assert!(!is_under_any(
            std::path::Path::new(r"C:\Tools\app.exe"),
            &roots
        ));
        assert!(!is_under_any(
            std::path::Path::new(r"C:\Tools\app.exe"),
            &[]
        ));
        assert!(!VOLATILE_LOCATION_HINT.contains("--"));
    }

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
    fn interrupted_startup_change_can_be_retried_without_reenabling_blocking() {
        use qt6_app::settings::{AppSettings, save_json};
        let dir =
            std::env::temp_dir().join(format!("qt6adb-startup-interrupted-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        let previous = AppSettings {
            watch_on_startup: true,
            blocking_enabled: false,
            ..Default::default()
        };
        let previous_registry = [Some((1, vec![1, 0])), None];
        save_json(
            &pending_startup_path(&path),
            &PendingStartupChange {
                registry: previous_registry.clone(),
                settings: Some(previous),
            },
        )
        .unwrap();
        AppSettings::default().save(&path).unwrap();
        assert!(
            recover_pending(&path, |_| Err(std::io::Error::other(
                "registry unavailable"
            )))
            .is_err()
        );
        assert!(pending_startup_path(&path).exists());
        recover_pending(&path, |value| {
            assert_eq!(value, &previous_registry);
            Ok(())
        })
        .unwrap();
        let restored = AppSettings::load(&path).unwrap();
        assert!(restored.watch_on_startup);
        assert!(!restored.blocking_enabled);
        assert!(!pending_startup_path(&path).exists());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn damaged_pending_change_is_quarantined_and_does_not_block_settings() {
        use qt6_app::settings::AppSettings;
        let dir =
            std::env::temp_dir().join(format!("qt6adb-startup-damaged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        AppSettings::default().save(&path).unwrap();
        std::fs::write(pending_startup_path(&path), b"{broken").unwrap();
        let untouched = |_: &_| panic!("손상된 기록으로 레지스트리를 바꾸면 안 된다");
        assert_eq!(
            recover_pending(&path, untouched).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert!(!pending_startup_path(&path).exists());
        recover_pending(&path, untouched).unwrap();
        // 설정 자체의 손상으로 오인되지 않는다 (차단 의도 유지).
        assert!(AppSettings::load(&path).unwrap().blocking_enabled);
        assert!(!qt6_app::settings::has_corrupt_backup(&path));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn busy_settings_error_names_the_available_alternatives() {
        let busy = std::io::Error::from(std::io::ErrorKind::WouldBlock);
        assert!(startup_change_error("등록", &busy).contains("--stop"));
        let other = std::io::Error::other("denied");
        assert!(!startup_change_error("등록", &other).contains("--stop"));
    }

    #[cfg(windows)]
    #[test]
    fn failed_startup_save_restores_registry_and_previous_intent() {
        use qt6_app::settings::AppSettings;
        use std::cell::RefCell;
        let dir =
            std::env::temp_dir().join(format!("qt6adb-startup-rollback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let previous = AppSettings {
            watch_on_startup: true,
            blocking_enabled: false,
            ..Default::default()
        };
        previous.save(&path).unwrap();
        let registry = RefCell::new([Some((1, vec![1, 0])), Some((3, vec![2, 0]))]);
        let expected = registry.borrow().clone();
        let result = apply_startup_change(
            &path,
            |settings| settings.watch_on_startup = false,
            || Ok(registry.borrow().clone()),
            || {
                *registry.borrow_mut() = [None, None];
                true
            },
            |before| {
                *registry.borrow_mut() = before.to_owned();
                Ok(())
            },
            |_| Err(std::io::Error::other("simulated settings save failure")),
        );
        assert!(result.is_err());
        assert_eq!(registry.into_inner(), expected);
        let settings = AppSettings::load(&path).unwrap();
        assert!(settings.watch_on_startup);
        assert!(!settings.blocking_enabled);
        assert!(!pending_startup_path(&path).exists());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
