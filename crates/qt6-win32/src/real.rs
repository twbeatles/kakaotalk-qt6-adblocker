//! 실제 Win32 후면 (Windows 전용).
//!
//! 읽기 전용 열거 + `SW_HIDE`/`SW_SHOWNA` 최소 액션만 제공한다.
//! `hosts`/DNS·주입·원격 메모리 쓰기는 일체 수행하지 않는다.

use qt6_core::{Rect, WindowNode};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, SMTO_ABORTIFHUNG, SW_HIDE, SW_SHOWNA,
    SendMessageTimeoutW, ShowWindow, WM_GETTEXT,
};
use windows::core::BOOL;

use super::api::{Win32Backend, Win32Error};

fn hwnd_to_i64(hwnd: HWND) -> i64 {
    hwnd.0 as isize as i64
}

fn i64_to_hwnd(hwnd: i64) -> HWND {
    HWND(hwnd as isize as *mut core::ffi::c_void)
}

fn window_text(hwnd: HWND) -> String {
    // 타 프로세스 창에는 크로스 프로세스 WM_GETTEXT가 전송되므로, 행걸림 창에
    // 블로킹되지 않게 타임아웃 읽기를 쓴다. 실패·타임아웃이면 빈 문자열로
    // 해당 서브트리를 건너뛴다 (불완전 보고는 호출자 budget이 담당).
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
        return String::new();
    }
    let len = copied.min(buf.len().saturating_sub(1));
    String::from_utf16_lossy(&buf[..len])
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len as usize])
}

extern "system" fn enum_tops_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let vec = unsafe { &mut *(lparam.0 as *mut Vec<i64>) };
    vec.push(hwnd_to_i64(hwnd));
    BOOL(1)
}

fn owner_of(hwnd: HWND) -> i64 {
    use windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow};
    unsafe {
        match GetWindow(hwnd, GW_OWNER) {
            Ok(o) => hwnd_to_i64(o),
            Err(_) => 0,
        }
    }
}

fn parent_of(hwnd: HWND) -> i64 {
    use windows::Win32::UI::WindowsAndMessaging::GetParent;
    unsafe {
        match GetParent(hwnd) {
            Ok(p) => hwnd_to_i64(p),
            Err(_) => 0,
        }
    }
}

fn detail_of(hwnd: HWND) -> Option<WindowNode> {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut r = core::mem::zeroed();
        GetWindowRect(hwnd, &mut r).ok()?;
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        Some(WindowNode {
            hwnd: hwnd_to_i64(hwnd),
            pid,
            class_name: class_name(hwnd),
            title: window_text(hwnd),
            visible: IsWindowVisible(hwnd).as_bool(),
            rect: Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            style,
            ex_style,
            owner: owner_of(hwnd),
            parent: parent_of(hwnd),
            children: Vec::new(),
            // 채움은 스냅샷 단계에서 수행 (깊이 제한 탐색).
            has_adfit_child: Some(false),
        })
    }
}

/// 자식 HWND 목록. `EnumChildWindows` 대신 `GetWindow(GW_CHILD/GW_HWNDNEXT)`
/// 반복을 쓴다: 자식이 없는 창에 대해 콜백 열거가 실패 코드(FALSE +
/// `E_HANDLE`/`SUCCESS`)를 돌려주는 실측 동작을 피하고, 빈 목록을 정상
/// 결과(`Some(vec![])`)로 구분하기 위해서다.
fn child_list(hwnd: HWND) -> Option<Vec<i64>> {
    use windows::Win32::UI::WindowsAndMessaging::{GW_CHILD, GW_HWNDNEXT, GetWindow};
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        let mut out = Vec::new();
        let mut cur = match GetWindow(hwnd, GW_CHILD) {
            Ok(h) => h,
            Err(_) => {
                // 자식 없음(null) 또는 열거 중 파괴. 부모 생존으로 구분한다.
                if !IsWindow(Some(hwnd)).as_bool() {
                    return None;
                }
                return Some(out);
            }
        };
        loop {
            out.push(hwnd_to_i64(cur));
            if out.len() >= 256 {
                break;
            }
            match GetWindow(cur, GW_HWNDNEXT) {
                Ok(next) => cur = next,
                Err(_) => break,
            }
        }
        Some(out)
    }
}

/// 서브트리 탐색 총 방문 상한. 비정상적으로 넓은 창 트리에서 라운드가
/// 멈추지 않도록, 초과 시 불완전(`None` → 호출자는 무조작)으로 보고한다.
pub const MAX_SUBTREE_VISITS: usize = 8192;

fn subtree_title_match(hwnd: HWND, token: &str, depth: usize, budget: &mut usize) -> Option<bool> {
    if depth == 0 {
        return Some(false);
    }
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    if window_text(hwnd).contains(token) {
        return Some(true);
    }
    let kids = child_list(hwnd)?;
    for kid in kids.iter().take(256) {
        match subtree_title_match(i64_to_hwnd(*kid), token, depth - 1, budget) {
            Some(true) => return Some(true),
            None => return None,
            Some(false) => {}
        }
    }
    Some(false)
}

/// 실제 Win32 후면. 상태를 갖지 않는다.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealWin32;

impl RealWin32 {
    pub fn new() -> Self {
        Self
    }

    /// 테스트·진단용: 방문 상한을 직접 지정한 토큰 탐색.
    pub fn subtree_has_token_with_budget(
        &self,
        hwnd: i64,
        token: &str,
        max_depth: usize,
        budget: usize,
    ) -> Option<bool> {
        let mut budget = budget;
        subtree_title_match(i64_to_hwnd(hwnd), token, max_depth.max(1), &mut budget)
    }
}

impl Win32Backend for RealWin32 {
    fn enum_top_windows(&self) -> Vec<i64> {
        let mut v: Vec<i64> = Vec::new();
        unsafe {
            let _ = EnumWindows(
                Some(enum_tops_proc),
                LPARAM(&mut v as *mut Vec<i64> as isize),
            );
        }
        v
    }

    fn window_detail(&self, hwnd: i64) -> Option<WindowNode> {
        detail_of(i64_to_hwnd(hwnd))
    }

    fn child_windows(&self, hwnd: i64) -> Vec<i64> {
        child_list(i64_to_hwnd(hwnd)).unwrap_or_default()
    }

    fn subtree_has_token(&self, hwnd: i64, token: &str, max_depth: usize) -> Option<bool> {
        self.subtree_has_token_with_budget(hwnd, token, max_depth, MAX_SUBTREE_VISITS)
    }

    fn hide_window(&mut self, hwnd: i64) -> Result<(), Win32Error> {
        unsafe {
            if !ShowWindow(i64_to_hwnd(hwnd), SW_HIDE).as_bool() {
                // 이미 숨겨져 있었을 수 있다; IsWindow로 생존만 확인한다.
                if !IsWindow(Some(i64_to_hwnd(hwnd))).as_bool() {
                    return Err(Win32Error::Gone(hwnd));
                }
            }
        }
        Ok(())
    }

    fn show_window_noactivate(&mut self, hwnd: i64) -> Result<(), Win32Error> {
        unsafe {
            let _ = ShowWindow(i64_to_hwnd(hwnd), SW_SHOWNA);
            if !IsWindow(Some(i64_to_hwnd(hwnd))).as_bool() {
                return Err(Win32Error::Gone(hwnd));
            }
        }
        Ok(())
    }

    fn is_window(&self, hwnd: i64) -> bool {
        unsafe { IsWindow(Some(i64_to_hwnd(hwnd))).as_bool() }
    }

    fn window_pid(&self, hwnd: i64) -> Option<u32> {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(i64_to_hwnd(hwnd), Some(&mut pid));
            if pid == 0 { None } else { Some(pid) }
        }
    }
}

/// 프로세스 열거: 이름이 일치하는 PID 목록 (I03 범위 제한용).
/// 실제 스냅샷 로직은 `process` 모듈 단일 진입점으로 위임한다.
pub fn find_pids_by_name(exe_name: &str) -> Vec<u32> {
    super::process::try_process_ids(exe_name)
        .map(|set| {
            let mut v: Vec<u32> = set
                .into_iter()
                .filter(|p| *p >= 0 && *p <= u32::MAX as i64)
                .map(|p| p as u32)
                .collect();
            v.sort_unstable();
            v
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausted_budget_reports_incomplete() {
        let backend = RealWin32::new();
        // 상한 0이면 어떤 창도 방문하지 않고 불완전(None)을 보고한다.
        assert_eq!(
            backend.subtree_has_token_with_budget(1, "AdFit NAS Advertisement", 4, 0),
            None
        );
        // 존재할 수 없는 창은 자식 열거 실패로 불완전(None)이다.
        assert_eq!(
            backend.subtree_has_token_with_budget(
                i64::MAX,
                "AdFit NAS Advertisement",
                4,
                MAX_SUBTREE_VISITS
            ),
            None
        );
    }
}
