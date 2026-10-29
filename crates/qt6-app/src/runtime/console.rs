//! 콘솔 확보 (SRP: GUI 서브시스템의 콘솔 바인딩만 담당).

/// 사용 가능한 콘솔을 확보한다. GUI 서브시스템 릴리스 바이너리도
/// 터미널에서 실행하면 부모 콘솔에 붙어 기존처럼 입출력한다.
/// 반환값: 출력 가능한 콘솔이 있으면 true.
#[cfg(windows)]
pub fn ensure_console() -> bool {
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetConsoleWindow,
        };
        if GetConsoleWindow() == HWND::default() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        GetConsoleWindow() != HWND::default()
    }
}

/// 비-Windows 빌드용 스텁: 상주 진입 판정에만 쓰인다.
#[cfg(not(windows))]
pub fn ensure_console() -> bool {
    false
}
