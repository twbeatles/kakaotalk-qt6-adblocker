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
const GLOBAL_MUTEX_NAME: windows::core::PCWSTR = w!("Global\\KakaoTalkQt6AdBlockerSingleInstance");
const GLOBAL_CONFIG_MUTEX_NAME: windows::core::PCWSTR = w!("Global\\KakaoTalkQt6AdBlocker_Config");
const ERROR_ALREADY_EXISTS: u32 = 183;

/// 뮤텍스가 확보된 네임스페이스.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutexScope {
    /// 전 세션 단일 인스턴스 (`Global\`). 다른 세션의 실행과도 배타적이다.
    Global,
    /// 세션 내 단일 인스턴스 (`Local\`). `Global\` 생성이 권한 부족으로
    /// 실패했을 때의 폴백으로, 같은 세션 보호는 유지된다.
    Local,
}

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

    /// 세션 범위를 넘어 단일 인스턴스를 보증한다.
    ///
    /// `Global\` 뮤텍스 생성을 먼저 시도한다. 이미 존재하면(다른 세션에서
    /// 실행 중) `AlreadyRunning`으로 차단하고, 생성 자체가 실패하면(일반
    /// 사용자 권한 등) `Local\`로 폴백한다. `Local\` 폴백 시에는 같은 세션의
    /// 중복만 막을 수 있으므로 호출자가 기록을 남겨야 한다.
    pub fn acquire_cross_session() -> Result<(Self, MutexScope), AlreadyRunning> {
        Self::acquire_pair(GLOBAL_MUTEX_NAME, MUTEX_NAME)
    }

    fn acquire_pair(
        global: windows::core::PCWSTR,
        local: windows::core::PCWSTR,
    ) -> Result<(Self, MutexScope), AlreadyRunning> {
        match unsafe { CreateMutexW(None, true, global) } {
            Ok(handle) => {
                if unsafe { GetLastError() } == WIN32_ERROR(ERROR_ALREADY_EXISTS) {
                    // 다른 세션이 이미 보유 중이다: 핸들을 닫고 차단한다.
                    let _ = unsafe { CloseHandle(handle) };
                    Err(AlreadyRunning)
                } else {
                    Ok((Self { handle }, MutexScope::Global))
                }
            }
            // 생성 실패(권한 부족 등): 같은 세션 보호로 폴백한다.
            Err(_) => Ok((Self::acquire_named(local)?, MutexScope::Local)),
        }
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
/// 더블클릭 사용자용이므로 명령줄 옵션 대신 트레이 위치와 메뉴 이름으로 안내한다.
pub const ALREADY_RUNNING_BODY: &str = "이미 실행 중입니다.\n\n작업 표시줄 오른쪽 아래 알림 영역(시계 옆, 숨겨진 아이콘 ^ 포함)의 차단기 아이콘을 오른쪽 클릭하면 메뉴가 열립니다.\n종료하려면 메뉴의 [복원 후 종료]를 누르세요.";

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
        let handle = unsafe { CreateMutexW(None, false, name) }.map_err(std::io::Error::other)?;
        Self::wait_on(handle)
    }

    /// 설정 트랜잭션을 세션 범위를 넘어 직렬화한다.
    /// `Global\` 생성이 권한 부족으로 실패하면 `Local\`로 폴백한다.
    pub fn acquire_cross_session() -> std::io::Result<(Self, MutexScope)> {
        Self::acquire_pair(GLOBAL_CONFIG_MUTEX_NAME, CONFIG_MUTEX_NAME)
    }

    fn acquire_pair(
        global: windows::core::PCWSTR,
        local: windows::core::PCWSTR,
    ) -> std::io::Result<(Self, MutexScope)> {
        match unsafe { CreateMutexW(None, false, global) } {
            Ok(handle) => Ok((Self::wait_on(handle)?, MutexScope::Global)),
            Err(_) => Ok((Self::acquire_named(local)?, MutexScope::Local)),
        }
    }

    fn wait_on(handle: HANDLE) -> std::io::Result<Self> {
        use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::WaitForSingleObject;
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
        assert!(ALREADY_RUNNING_BODY.contains("[복원 후 종료]"));
        // GUI 사용자에게 명령줄 옵션을 요구하지 않는다.
        assert!(!ALREADY_RUNNING_BODY.contains("--"));
    }

    #[test]
    fn second_acquire_fails_until_guard_is_dropped() {
        let name = w!("Local\\KakaoTalkQt6AdBlocker_mutex_hold_test");
        let first = InstanceMutex::acquire_named(name).expect("first acquire");
        assert!(InstanceMutex::acquire_named(name).is_err());
        drop(first);
        assert!(InstanceMutex::acquire_named(name).is_ok());
    }

    #[test]
    fn cross_session_acquire_blocks_second_guard() {
        // 제품 뮤텍스명과 겹치지 않는 테스트 전용 이름 쌍을 쓴다.
        let (first, scope) = InstanceMutex::acquire_pair(
            w!("Global\\KakaoTalkQt6AdBlockerTestPair"),
            w!("Local\\KakaoTalkQt6AdBlockerTestPair"),
        )
        .expect("first cross-session acquire");
        // 환경에 따라 Global 생성 또는 Local 폴백 중 하나다.
        assert!(matches!(scope, MutexScope::Global | MutexScope::Local));
        // 첫 가드가 살아있는 동안 두 번째 확보는 범위와 무관하게 거부된다.
        assert!(
            InstanceMutex::acquire_pair(
                w!("Global\\KakaoTalkQt6AdBlockerTestPair"),
                w!("Local\\KakaoTalkQt6AdBlockerTestPair"),
            )
            .is_err()
        );
        drop(first);
        let (second, _) = InstanceMutex::acquire_pair(
            w!("Global\\KakaoTalkQt6AdBlockerTestPair"),
            w!("Local\\KakaoTalkQt6AdBlockerTestPair"),
        )
        .expect("reacquire after drop");
        drop(second);
    }

    #[test]
    fn cross_session_config_mutex_acquires_and_releases() {
        let (guard, scope) = ConfigMutex::acquire_pair(
            w!("Global\\KakaoTalkQt6AdBlockerTestConfig"),
            w!("Local\\KakaoTalkQt6AdBlockerTestConfig"),
        )
        .expect("config cross-session acquire");
        assert!(matches!(scope, MutexScope::Global | MutexScope::Local));
        drop(guard);
        // 해제 후에는 즉시 다시 잡힌다 (5초 대기에 걸리지 않음).
        let (guard, _) = ConfigMutex::acquire_pair(
            w!("Global\\KakaoTalkQt6AdBlockerTestConfig"),
            w!("Local\\KakaoTalkQt6AdBlockerTestConfig"),
        )
        .expect("config reacquire");
        drop(guard);
    }
}
