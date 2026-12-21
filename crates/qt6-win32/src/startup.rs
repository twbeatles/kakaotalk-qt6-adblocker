//! HKCU 시작프로그램 등록 (참조 저장소 `kakao-win32/src/startup.rs` 이식).
//!
//! 원본: `kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-win32/src/startup.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 값 이름 독립화 (`KakaoTalkQt6AdBlocker`).

#![cfg(windows)]

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};
use windows::core::{PCWSTR, w};

const RUN_KEY: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED_KEY: PCWSTR =
    w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const VALUE_NAME: PCWSTR = w!("KakaoTalkQt6AdBlocker");

/// 로그인 자동 시작 등록의 실효 상태.
///
/// `Run` 값 존재만 보던 기존 판정은 "등록됐는데 재부팅하면 실행 안 됨"을
/// 설명하지 못했다. 실제 현장 원인(재다운로드로 폴더가 ` (1)`로 바뀌어
/// 등록 경로가 사라진 경우)을 잡기 위해 실행 경로 일치까지 본다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupState {
    /// `Run`이 이 실행 파일을 가리키고 시스템 승인도 켜져 있다.
    Current,
    /// `Run` 값은 있으나 이 실행 파일이 아니다 (폴더 이동·재다운로드 등).
    /// 재부팅하면 죽은 경로를 실행하려 하므로 시작되지 않는다.
    Stale,
    /// `Run` 값은 있으나 작업 관리자 등에서 사용 중지로 꺼져 있다.
    /// 탐색기가 로그온 실행을 건너뛴다.
    Disabled,
    /// `Run` 값이 없다.
    Missing,
}

impl StartupState {
    pub fn as_str(self) -> &'static str {
        match self {
            StartupState::Current => "current",
            StartupState::Stale => "stale",
            StartupState::Disabled => "disabled",
            StartupState::Missing => "missing",
        }
    }
}

/// 등록 명령줄에서 실행 파일 부분만 꺼낸다.
///
/// `"C:\dir\app.exe" --tray` → `C:\dir\app.exe`,
/// `C:\dir\app.exe --tray` → `C:\dir\app.exe`.
/// 따옴표가 깨졌거나 비어 있으면 `None`.
pub fn run_command_exe(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }
    let exe = if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        rest[..end].trim()
    } else {
        trimmed.split_whitespace().next()?
    };
    if exe.is_empty() {
        return None;
    }
    Some(PathBuf::from(exe))
}

fn normalize_exe(path: &Path) -> String {
    let mut text = path.as_os_str().to_string_lossy().replace('/', "\\");
    // `current_exe`가 돌려주는 확장 길이(`\\?\`) 접두를 벗긴다.
    if let Some(rest) = text.strip_prefix("\\\\?\\UNC\\") {
        text = format!("\\\\{rest}");
    } else if let Some(rest) = text.strip_prefix("\\\\?\\") {
        text = rest.to_string();
    } else if let Some(rest) = text.strip_prefix("\\??\\") {
        text = rest.to_string();
    }
    text = text.trim_end_matches('\\').to_string();
    text.to_lowercase()
}

/// 두 경로가 같은 실행 파일을 가리키는가.
///
/// 표기 차이(대소문자·`/`·`\\?\` 접두)는 정규화하고, 그래도 다르면
/// 8.3 짧은 이름·심링크 같은 경우를 위해 실제 파일 기준으로 확정한다.
pub fn same_executable(a: &Path, b: &Path) -> bool {
    if normalize_exe(a) == normalize_exe(b) {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => normalize_exe(&x) == normalize_exe(&y),
        _ => false,
    }
}

/// 레지스트리 값만으로 실효 상태를 판정한다 (순수 함수, 단위 테스트용).
pub fn effective_startup_state(
    run_command: Option<&str>,
    approved_blob: &[u8],
    current_exe: &Path,
) -> StartupState {
    let Some(command) = run_command else {
        return StartupState::Missing;
    };
    if !startup_approved_is_enabled(approved_blob) {
        return StartupState::Disabled;
    }
    match run_command_exe(command) {
        Some(exe) if same_executable(&exe, current_exe) => StartupState::Current,
        _ => StartupState::Stale,
    }
}

/// 현재 실행 파일 기준 실효 상태 (레지스트리 읽기 포함).
pub fn startup_state_for_current_exe() -> StartupState {
    let command = get_run_command();
    let approved = read_startup_approved();
    let current =
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kakaotalk-qt6-adblocker.exe"));
    effective_startup_state(command.as_deref(), &approved, &current)
}

/// Disabled 상태에서 등록 경로까지 죽었으면 함께 알린다 (사용 중지 +
/// 경로 이동이 겹치면 Disabled로만 보고돼 복구가 지연되기 때문).
fn disabled_stale_note(command: &Option<String>) -> &'static str {
    match command.as_deref().and_then(run_command_exe) {
        Some(exe) => {
            let current = std::env::current_exe()
                .unwrap_or_else(|_| PathBuf::from("kakaotalk-qt6-adblocker.exe"));
            if same_executable(&exe, &current) {
                ""
            } else {
                "; registered path is also stale"
            }
        }
        None => "; registered command is unreadable",
    }
}

/// `--startup-status`·`--self-check`용 한 줄 요약.
pub fn startup_status_line() -> String {
    let command = get_run_command();
    let state = startup_state_for_current_exe();
    match state {
        StartupState::Current => format!("startup: registered: {}", command.unwrap_or_default()),
        StartupState::Missing => "startup: not registered".to_string(),
        StartupState::Stale => format!(
            "startup: stale: registered={} current={} (re-register to repair)",
            command.unwrap_or_default(),
            std::env::current_exe().unwrap_or_default().display()
        ),
        StartupState::Disabled => format!(
            "startup: disabled: {} (re-register to re-enable){}",
            command.as_deref().unwrap_or_default(),
            disabled_stale_note(&command),
        ),
    }
}

pub fn startup_approved_is_enabled(data: &[u8]) -> bool {
    match data.first() {
        Some(flag) => flag & 1 == 0,
        None => true,
    }
}

pub fn startup_approved_enable_blob() -> [u8; 12] {
    let mut blob = [0u8; 12];
    blob[0] = 0x02;
    blob
}

/// Run 키 읽기 가능 여부. 새 프로필에 키 자체가 없는 것도 정상이다.
pub fn run_key_status_is_accessible(status: WIN32_ERROR) -> bool {
    status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND
}

pub fn probe_run_key_readable() -> bool {
    let mut key = HKEY::default();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_READ, &mut key) };
    if status == ERROR_SUCCESS {
        let _ = unsafe { RegCloseKey(key) };
    }
    run_key_status_is_accessible(status)
}

pub fn probe_run_key_writable() -> bool {
    let mut key = HKEY::default();
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_SET_VALUE, &mut key) };
    if status == ERROR_SUCCESS {
        let _ = unsafe { RegCloseKey(key) };
    }
    run_key_status_is_accessible(status)
}

/// Exact values used to compensate an interrupted startup change.
pub type StartupRegistration = [Option<(u32, Vec<u8>)>; 2];

pub fn snapshot_startup_registration() -> std::io::Result<StartupRegistration> {
    Ok([
        read_startup_value(RUN_KEY)?,
        read_startup_value(APPROVED_KEY)?,
    ])
}

fn read_startup_value(subkey: PCWSTR) -> std::io::Result<Option<(u32, Vec<u8>)>> {
    let mut key = HKEY::default();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut key) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok().map_err(std::io::Error::other)?;
    let result = (|| {
        let mut size = 0;
        let mut kind = REG_VALUE_TYPE::default();
        let status = unsafe {
            RegQueryValueExW(
                key,
                VALUE_NAME,
                None,
                Some(&mut kind),
                None,
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        status.ok().map_err(std::io::Error::other)?;
        if size > 65_536 {
            return Err(std::io::Error::other("startup registry value is too large"));
        }
        let mut bytes = vec![0; size as usize];
        let status = unsafe {
            RegQueryValueExW(
                key,
                VALUE_NAME,
                None,
                Some(&mut kind),
                Some(bytes.as_mut_ptr()),
                Some(&mut size),
            )
        };
        status.ok().map_err(std::io::Error::other)?;
        bytes.truncate(size as usize);
        Ok(Some((kind.0, bytes)))
    })();
    let _ = unsafe { RegCloseKey(key) };
    result
}

pub fn restore_startup_registration(previous: &StartupRegistration) -> std::io::Result<()> {
    for (subkey, value) in [RUN_KEY, APPROVED_KEY].into_iter().zip(previous) {
        if read_startup_value(subkey)?.as_ref() == value.as_ref() {
            continue;
        }
        let mut key = HKEY::default();
        let status = if value.is_some() {
            unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    subkey,
                    None,
                    PCWSTR::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut key,
                    None,
                )
            }
        } else {
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_SET_VALUE, &mut key) }
        };
        if status == ERROR_FILE_NOT_FOUND && value.is_none() {
            continue;
        }
        status.ok().map_err(std::io::Error::other)?;
        let status = match value {
            Some((kind, bytes)) => unsafe {
                RegSetValueExW(key, VALUE_NAME, Some(0), REG_VALUE_TYPE(*kind), Some(bytes))
            },
            None => unsafe { RegDeleteValueW(key, VALUE_NAME) },
        };
        let _ = unsafe { RegCloseKey(key) };
        if value.is_some() || status != ERROR_FILE_NOT_FOUND {
            status.ok().map_err(std::io::Error::other)?;
        }
    }
    Ok(())
}

pub fn get_run_command() -> Option<String> {
    let mut key = HKEY::default();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_READ, &mut key) };
    if status != ERROR_SUCCESS {
        return None;
    }
    // 먼저 크기를 물어 고정 버퍼의 ERROR_MORE_DATA 오판을 피한다.
    let mut size = 0u32;
    let mut kind = REG_VALUE_TYPE::default();
    let status = unsafe {
        RegQueryValueExW(
            key,
            VALUE_NAME,
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        let _ = unsafe { RegCloseKey(key) };
        return None;
    }
    let mut data = vec![0u16; (size as usize).div_ceil(2).max(1)];
    let mut size = (data.len() * 2) as u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            VALUE_NAME,
            None,
            Some(&mut kind),
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return None;
    }
    let chars = (size as usize) / 2;
    let end = data[..chars.min(data.len())]
        .iter()
        .position(|ch| *ch == 0)
        .unwrap_or(chars.min(data.len()));
    Some(String::from_utf16_lossy(&data[..end]))
}

pub fn set_run_command(command: &str) -> bool {
    let mut key = HKEY::default();
    // 없으면 생성한다: 새 프로필에는 HKCU\...\Run 자체가 없을 수 있다.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return false;
    }
    let mut wide: Vec<u16> = command.encode_utf16().collect();
    wide.push(0);
    // SAFETY: `wide`가 동기 호출 동안 살아있으므로 [ptr, ptr + len*2)는 유효하다.
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
    let status = unsafe { RegSetValueExW(key, VALUE_NAME, Some(0), REG_SZ, Some(bytes)) };
    let _ = unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return false;
    }
    set_startup_approved_enabled()
}

pub fn delete_run_command() -> bool {
    let mut key = HKEY::default();
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_SET_VALUE, &mut key) };
    if status == ERROR_FILE_NOT_FOUND {
        return delete_startup_approved();
    }
    if status != ERROR_SUCCESS {
        return false;
    }
    let status = unsafe { RegDeleteValueW(key, VALUE_NAME) };
    let _ = unsafe { RegCloseKey(key) };
    cleanup_approval_after_run_removal(status, delete_startup_approved)
}

fn cleanup_approval_after_run_removal(status: WIN32_ERROR, cleanup: impl FnOnce() -> bool) -> bool {
    run_key_status_is_accessible(status) && cleanup()
}

pub fn ensure_startup_approved_enabled() -> bool {
    if startup_approved_is_enabled(&read_startup_approved()) {
        return true;
    }
    set_startup_approved_enabled()
}

fn read_startup_approved() -> Vec<u8> {
    let mut key = HKEY::default();
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, APPROVED_KEY, Some(0), KEY_READ, &mut key) };
    if status != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut data = vec![0u8; 16];
    let mut size = data.len() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    let status = unsafe {
        RegQueryValueExW(
            key,
            VALUE_NAME,
            None,
            Some(&mut kind),
            Some(data.as_mut_ptr()),
            Some(&mut size),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return Vec::new();
    }
    data.truncate(size as usize);
    data
}

fn set_startup_approved_enabled() -> bool {
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            APPROVED_KEY,
            Some(0),
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        // 승인 키가 없으면 Run 값만으로 충분하다.
        return true;
    }
    if status != ERROR_SUCCESS {
        return false;
    }
    let blob = startup_approved_enable_blob();
    let status = unsafe { RegSetValueExW(key, VALUE_NAME, Some(0), REG_BINARY, Some(&blob)) };
    let _ = unsafe { RegCloseKey(key) };
    status == ERROR_SUCCESS
}

fn delete_startup_approved() -> bool {
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            APPROVED_KEY,
            Some(0),
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return true;
    }
    if status != ERROR_SUCCESS {
        return false;
    }
    let status = unsafe { RegDeleteValueW(key, VALUE_NAME) };
    let _ = unsafe { RegCloseKey(key) };
    status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND
}

/// 사용자의 실제 다운로드 폴더 (Known Folder, 위치를 옮긴 경우 포함).
#[cfg(windows)]
pub fn known_downloads_dir() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const core::ffi::c_void));
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

    #[test]
    fn failed_run_removal_preserves_the_approval_marker() {
        assert!(!cleanup_approval_after_run_removal(
            ERROR_ACCESS_DENIED,
            || { panic!("approval marker must stay while Run remains registered") }
        ));
        assert!(cleanup_approval_after_run_removal(ERROR_SUCCESS, || true));
        assert!(cleanup_approval_after_run_removal(
            ERROR_FILE_NOT_FOUND,
            || true
        ));
        assert!(!cleanup_approval_after_run_removal(ERROR_SUCCESS, || false));
    }
}
