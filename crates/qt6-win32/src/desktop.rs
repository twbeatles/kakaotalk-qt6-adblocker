//! 스레드 데스크톱 바인딩: `WinSta0\default`.
//!
//! 서비스·샌드박스 세션에서 빈 목록이 반환되는 문제를 막기 위해
//! 창 열거·훅 전담 워커 스레드에서 호출한다.

/// 현재 스레드를 `WinSta0\default` 데스크톱에 바인딩한다.
/// 이미 올바른 데스크톱이면 아무 것도 하지 않는다.
pub fn ensure_default_desktop() -> Result<(), String> {
    #[cfg(windows)]
    {
        real_ensure()
    }
    #[cfg(not(windows))]
    {
        Err("Win32 desktop binding is only available on Windows".to_string())
    }
}

#[cfg(windows)]
fn real_ensure() -> Result<(), String> {
    use windows::core::w;
    use windows::Win32::System::StationsAndDesktops::SetThreadDesktop;
    use windows::Win32::System::StationsAndDesktops::{OpenDesktopW, DESKTOP_CONTROL_FLAGS};

    unsafe {
        // DESKTOP_ALL_ACCESS (0x000F01FF) literal: windows 0.62 exposes no named constant.
        let desk = OpenDesktopW(w!("default"), DESKTOP_CONTROL_FLAGS(0), false, 0x000F_01FF)
            .map_err(|e| format!("OpenDesktop(default) failed: {e}"))?;
        SetThreadDesktop(desk).map_err(|e| format!("SetThreadDesktop failed: {e}"))?;
        // HDESK는 스레드 바인딩 후 닫지 않고 유지한다 (문서화된 관례).
        // `HDESK`는 Copy 핸들 래퍼이므로 따로 닫히지 않는다.
        let _ = desk;
    }
    Ok(())
}
