//! HWND 변환·열거 콜백 (SRP: 핸들 값 변환과 최상위 열거만 담당).

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::core::BOOL;

pub(crate) fn hwnd_to_i64(hwnd: HWND) -> i64 {
    hwnd.0 as isize as i64
}

pub(crate) fn i64_to_hwnd(hwnd: i64) -> HWND {
    HWND(hwnd as isize as *mut core::ffi::c_void)
}

pub(super) extern "system" fn enum_tops_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let vec = unsafe { &mut *(lparam.0 as *mut Vec<i64>) };
    vec.push(hwnd_to_i64(hwnd));
    BOOL(1)
}

pub(super) fn owner_of(hwnd: HWND) -> i64 {
    use windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow};
    unsafe {
        match GetWindow(hwnd, GW_OWNER) {
            Ok(o) => hwnd_to_i64(o),
            Err(_) => 0,
        }
    }
}

pub(super) fn parent_of(hwnd: HWND) -> i64 {
    use windows::Win32::UI::WindowsAndMessaging::GetParent;
    unsafe {
        match GetParent(hwnd) {
            Ok(p) => hwnd_to_i64(p),
            Err(_) => 0,
        }
    }
}
