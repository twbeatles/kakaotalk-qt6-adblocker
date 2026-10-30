//! 시작프로그램 실효 상태 판정 테스트 (레지스트리 불필요, 순수 함수만).
//!
//! 현장 장애 재현: `Run` 값은 옛 폴더를 가리키는데 실행 중인 exe는
//! 재다운로드된 새 폴더(` (1)`)에 있어 재부팅하면 실행되지 않았다.
//! 기존 판정(`get_run_command().is_some()`)은 이를 "등록됨"으로 봤다.

#![cfg(windows)]

use std::path::{Path, PathBuf};

use qt6_win32::{StartupState, effective_startup_state, run_command_exe, same_executable};

#[test]
fn run_command_exe_parses_quoted_and_bare_commands() {
    assert_eq!(
        run_command_exe("\"C:\\Tools\\app dir\\a.exe\" --tray"),
        Some(PathBuf::from("C:\\Tools\\app dir\\a.exe"))
    );
    assert_eq!(
        run_command_exe("C:\\Tools\\a.exe --tray --shadow"),
        Some(PathBuf::from("C:\\Tools\\a.exe"))
    );
    assert_eq!(
        run_command_exe("\"C:\\a.exe\""),
        Some(PathBuf::from("C:\\a.exe"))
    );
    assert_eq!(run_command_exe(""), None);
    assert_eq!(run_command_exe("\"C:\\a.exe"), None);
    assert_eq!(run_command_exe("\"\""), None);
}

#[test]
fn same_executable_ignores_case_separators_and_verb_prefix() {
    let a = Path::new("C:\\Tools\\AdBlocker\\a.exe");
    let b = Path::new("c:/tools/adblocker/a.exe");
    assert!(same_executable(a, b));
    let verb = Path::new("\\\\?\\C:\\Tools\\AdBlocker\\a.exe");
    assert!(same_executable(a, verb));
    let other = Path::new("C:\\Tools\\AdBlocker (1)\\a.exe");
    assert!(!same_executable(a, other));
}

#[test]
fn canonical_fallback_still_matches_real_file() {
    let dir = std::env::temp_dir().join(format!("qt6adb-sameexe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("probe.exe");
    std::fs::write(&file, b"x").unwrap();
    let upper = PathBuf::from(file.to_string_lossy().to_uppercase());
    assert!(same_executable(&file, &upper));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn effective_state_reports_the_reported_reboot_failure() {
    // 등록은 옛 폴더, 실행 중은 새 폴더(` (1)`). 실효 상태는 Stale이다.
    let registered = Some(
        "\"C:\\Users\\me\\Downloads\\kakaotalk-qt6-adblocker-windows-x64\\kakaotalk-qt6-adblocker.exe\" --tray",
    );
    let current = Path::new(
        "C:\\Users\\me\\Downloads\\kakaotalk-qt6-adblocker-windows-x64 (1)\\kakaotalk-qt6-adblocker.exe",
    );
    assert_eq!(
        effective_startup_state(registered, &[], current),
        StartupState::Stale
    );
    let registered = Some("\"C:\\Tools\\a.exe\" --tray");
    let current = Path::new("C:\\TOOLS\\a.exe");
    assert_eq!(
        effective_startup_state(registered, &[], current),
        StartupState::Current
    );
}

#[test]
fn effective_state_covers_disabled_and_missing() {
    let registered = Some("\"C:\\Tools\\a.exe\" --tray");
    let current = Path::new("C:\\Tools\\a.exe");
    // 작업 관리자 사용 중지(첫 바이트 홀수)면 Disabled가 Stale보다 우선한다.
    assert_eq!(
        effective_startup_state(registered, &[0x03, 0, 0, 0], current),
        StartupState::Disabled
    );
    assert_eq!(
        effective_startup_state(registered, &[0x02, 0, 0, 0], current),
        StartupState::Current
    );
    assert_eq!(
        effective_startup_state(None, &[], current),
        StartupState::Missing
    );
    assert_eq!(StartupState::Stale.as_str(), "stale");
    assert_eq!(StartupState::Current.as_str(), "current");
    assert_eq!(StartupState::Disabled.as_str(), "disabled");
    assert_eq!(StartupState::Missing.as_str(), "missing");
}
