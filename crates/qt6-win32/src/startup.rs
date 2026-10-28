//! HKCU 시작프로그램 등록 (참조 저장소 `kakao-win32/src/startup.rs` 이식).
//!
//! 원본: `D:\twbeatles-repos\kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-win32/src/startup.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 값 이름 독립화 (`KakaoTalkQt6AdBlocker`).

#![cfg(windows)]

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE,
};

const RUN_KEY: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED_KEY: PCWSTR =
    w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const VALUE_NAME: PCWSTR = w!("KakaoTalkQt6AdBlocker");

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
    let approved = delete_startup_approved();
    (status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND) && approved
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
    if status != ERROR_SUCCESS {
        // 승인 키가 없으면 Run 값만으로 충분하다.
        return true;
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
