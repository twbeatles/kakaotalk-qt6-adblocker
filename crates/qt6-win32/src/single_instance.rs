//! 단일 인스턴스·설정 뮤텍스 (참조 저장소 `kakao-win32/src/single_instance.rs` 이식).
//!
//! 원본: `D:\twbeatles-repos\kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-win32/src/single_instance.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 뮤텍스명을 독립 이름(`KakaoTalkQt6AdBlockerSingleInstance`,
//! `KakaoTalkQt6AdBlocker_Config`)으로 교체 — 원본 제품명·경로 재사용 금지
//! (docs/PROVENANCE.md 방침).

#![cfg(windows)]

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, WIN32_ERROR};
use windows::Win32::System::Threading::CreateMutexW;

const MUTEX_NAME: windows::core::PCWSTR = w!("Local\\KakaoTalkQt6AdBlockerSingleInstance");
const CONFIG_MUTEX_NAME: windows::core::PCWSTR = w!("Local\\KakaoTalkQt6AdBlocker_Config");
const ERROR_ALREADY_EXISTS: u32 = 183;

pub struct InstanceMutex {
    handle: HANDLE,
}

impl InstanceMutex {
    pub fn acquire() -> Result<Self, AlreadyRunning> {
        Self::acquire_named(MUTEX_NAME)
    }

    pub fn acquire_named(name: windows::core::PCWSTR) -> Result<Self, AlreadyRunning> {
        let handle = unsafe { CreateMutexW(None, true, name) }.map_err(|_| AlreadyRunning)?;
        if unsafe { GetLastError() } == WIN32_ERROR(ERROR_ALREADY_EXISTS) {
            let _ = unsafe { CloseHandle(handle) };
            return Err(AlreadyRunning);
        }
        Ok(Self { handle })
    }
}

impl Drop for InstanceMutex {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

#[derive(Debug)]
pub struct AlreadyRunning;

/// 진단·업데이트 프로세스 간 설정 트랜잭션 직렬화.
/// 프로세스 종료 시 OS가 소유권을 해제한다.
pub struct ConfigMutex(HANDLE);

impl ConfigMutex {
    pub fn acquire() -> std::io::Result<Self> {
        use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::WaitForSingleObject;
        let handle = unsafe { CreateMutexW(None, false, CONFIG_MUTEX_NAME) }
            .map_err(std::io::Error::other)?;
        let result = unsafe { WaitForSingleObject(handle, 5000) };
        if result == WAIT_OBJECT_0 || result == WAIT_ABANDONED {
            Ok(Self(handle))
        } else {
            let _ = unsafe { CloseHandle(handle) };
            Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "configuration is busy",
            ))
        }
    }
}

impl Drop for ConfigMutex {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Threading::ReleaseMutex(self.0) };
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    #[test]
    fn second_acquire_fails_until_guard_is_dropped() {
        let name = w!("Local\\KakaoTalkQt6AdBlocker_mutex_hold_test");
        let first = InstanceMutex::acquire_named(name).expect("first acquire");
        assert!(InstanceMutex::acquire_named(name).is_err());
        drop(first);
        assert!(InstanceMutex::acquire_named(name).is_ok());
    }
}
