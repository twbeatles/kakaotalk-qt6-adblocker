//! 창 텍스트·클래스 읽기 (SRP: 제목/클래스 조회와 실패 구분만 담당).
//!
//! 타임아웃 읽기로 행걸림 창에 블로킹되지 않는다. 읽기 실패(`None`)와
//! 빈 제목(`Some("")`)을 구분한다: 실패를 빈 문자열로 취급하면 광고 토큰을
//! 놓고도 `없음`으로 단정해 탐지 누락(미차단)이 된다 (I06).

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_GETTEXT,
};

/// 타임아웃 제목 읽기: 성공이면 `Some(제목)`(빈 제목도 `Some("")`),
/// 행걸림·파괴 등 실패·타임아웃이면 `None`이다. 호출자는 `None`을 불완전
/// 관찰로 보고해야 한다: 빈 문자열로 취급해 `없음`으로 단정하면 광고 토큰을
/// 놓치고도 `불완전`이 아닌 `없음`이 되어 탐지 누락(미차단)이 된다 (I06).
pub(super) fn window_text_opt(hwnd: HWND) -> Option<String> {
    // 타 프로세스 창에는 크로스 프로세스 WM_GETTEXT가 전송되므로, 행걸림 창에
    // 블로킹되지 않게 타임아웃 읽기를 쓴다.
    let mut buf = [0u16; 512];
    let mut copied = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_GETTEXT,
            windows::Win32::Foundation::WPARAM(buf.len()),
            windows::Win32::Foundation::LPARAM(buf.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            Some(&mut copied as *mut usize),
        )
    };
    if sent.0 == 0 {
        return None;
    }
    let len = copied.min(buf.len().saturating_sub(1));
    Some(String::from_utf16_lossy(&buf[..len]))
}

pub(super) fn window_text(hwnd: HWND) -> String {
    // 노드 제목: 읽기 실패면 빈 문자열로 둔다 (판정은 소유자·클래스·기하학 등
    // 구조 신호와 함께 fail-closed로 걸러진다). 토큰 탐색은 `window_text_opt`로
    // 실패와 빈 제목을 구분한다.
    window_text_opt(hwnd).unwrap_or_default()
}

pub(super) fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len as usize])
}
