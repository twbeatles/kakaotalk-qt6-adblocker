//! 단일 인스턴스·설정 뮤텍스 (참조 저장소 `kakao-win32/src/single_instance.rs` 이식).
//!
//! 원본: `kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-win32/src/single_instance.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 뮤텍스명을 독립 이름(`KakaoTalkQt6AdBlockerSingleInstance`,
//! `KakaoTalkQt6AdBlocker_Config`)으로 교체 — 원본 제품명·경로 재사용 금지
//! (docs/PROVENANCE.md 방침).

#![cfg(windows)]

use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, WIN32_ERROR};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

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

/// 중복 실행 거부 안내 문구 (콘솔·메시지 박스·로그가 공유).
pub const ALREADY_RUNNING_TITLE: &str = "카카오톡 Qt6 광고 차단기";
pub const ALREADY_RUNNING_BODY: &str = "이미 실행 중입니다.\n\n상주 감시기가 동작 중입니다. 트레이 메뉴의 [복원 후 종료] 또는 `--stop`으로 종료한 뒤 다시 실행하세요.";

/// 콘솔이 없는 GUI 실행(더블클릭·로그인 시작)에서 두 번째 인스턴스가
/// 조용히 끝나지 않게 메시지 박스로 알린다. 콘솔 실행은 호출자가
/// stderr로 안내하고 이 함수는 쓰지 않는다.
pub fn notify_already_running() {
    show_message_box(ALREADY_RUNNING_TITLE, ALREADY_RUNNING_BODY, false);
}

/// 콘솔이 없는 실행(트레이에서 시작한 `--update` 등)의 결과 안내.
/// 출력할 곳이 없으므로 메시지 박스로 알린다.
pub fn show_message_box(title: &str, body: &str, is_error: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW,
    };
    use windows::core::PCWSTR;
    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let body: Vec<u16> = body.encode_utf16().chain(std::iter::once(0)).collect();
    let icon = if is_error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | icon,
        );
    }
}

/// 진단·업데이트 프로세스 간 설정 트랜잭션 직렬화.
/// 프로세스 종료 시 OS가 소유권을 해제한다.
pub struct ConfigMutex(HANDLE);

impl ConfigMutex {
    pub fn acquire() -> std::io::Result<Self> {
        Self::acquire_named(CONFIG_MUTEX_NAME)
    }

    pub fn acquire_named(name: windows::core::PCWSTR) -> std::io::Result<Self> {
        use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::WaitForSingleObject;
        let handle = unsafe { CreateMutexW(None, false, name) }.map_err(std::io::Error::other)?;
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
    fn already_running_notice_names_exit_path() {
        assert!(ALREADY_RUNNING_TITLE.contains("광고 차단기"));
        assert!(ALREADY_RUNNING_BODY.contains("이미 실행 중"));
        assert!(ALREADY_RUNNING_BODY.contains("--stop"));
    }

    #[test]
    fn second_acquire_fails_until_guard_is_dropped() {
        let name = w!("Local\\KakaoTalkQt6AdBlocker_mutex_hold_test");
        let first = InstanceMutex::acquire_named(name).expect("first acquire");
        assert!(InstanceMutex::acquire_named(name).is_err());
        drop(first);
        assert!(InstanceMutex::acquire_named(name).is_ok());
    }
}
