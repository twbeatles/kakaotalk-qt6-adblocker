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

/// 타임아웃 제목 읽기: 성공이면 `Some(제목)`(빈 제목도 `Some("")`),
/// 행걸림·파괴 등 실패·타임아웃이면 `None`이다. 호출자는 `None`을 불완전
/// 관찰로 보고해야 한다: 빈 문자열로 취급해 `없음`으로 단정하면 광고 토큰을
/// 놓치고도 `불완전`이 아닌 `없음`이 되어 탐지 누락(미차단)이 된다 (I06).
fn window_text_opt(hwnd: HWND) -> Option<String> {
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

fn window_text(hwnd: HWND) -> String {
    // 노드 제목: 읽기 실패면 빈 문자열로 둔다 (판정은 소유자·클래스·기하학 등
    // 구조 신호와 함께 fail-closed로 걸러진다). 토큰 탐색은 `window_text_opt`로
    // 실패와 빈 제목을 구분한다.
    window_text_opt(hwnd).unwrap_or_default()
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
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    // 읽기 실패·타임아웃은 불완전이다 (`?`로 `None` 전파). 빈 문자열로 취급해
    // 다음 자식으로 넘어가면 토큰을 놓친다.
    let text = window_text_opt(hwnd)?;
    if text.contains(token) {
        return Some(true);
    }
    if depth == 0 {
        // 최대 깊이 노드의 제목도 검사한다: 이전에는 검사 없이 `Some(false)`를
        // 돌려줘, 한 겹만 깊어져도 광고 토큰을 `없음`으로 오보고했다 (미차단).
        return Some(false);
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
    fn stamp_window(&mut self, hwnd: i64) -> Option<u64> {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::UI::WindowsAndMessaging::SetPropW;
        use windows::core::w;
        if let Some(stamp) = self.window_stamp(hwnd) {
            return Some(stamp);
        }
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let stamp = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos() as u64
            ^ (u64::from(std::process::id()) << 32)
            ^ SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
            | 1;
        unsafe {
            SetPropW(
                i64_to_hwnd(hwnd),
                w!("KakaoTalkQt6AdBlocker.WindowIdentity.v1"),
                Some(HANDLE(stamp as usize as *mut _)),
            )
            .ok()?;
        }
        (self.window_stamp(hwnd) == Some(stamp)).then_some(stamp)
    }

    fn window_stamp(&self, hwnd: i64) -> Option<u64> {
        use windows::Win32::UI::WindowsAndMessaging::GetPropW;
        use windows::core::w;
        let stamp = unsafe {
            GetPropW(
                i64_to_hwnd(hwnd),
                w!("KakaoTalkQt6AdBlocker.WindowIdentity.v1"),
            )
        }
        .0 as usize as u64;
        (stamp != 0).then_some(stamp)
    }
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
    fn instance_stamp_lives_on_the_window_and_ends_with_it() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
        use windows::core::w;
        let window = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let hwnd = hwnd_to_i64(window);
        let mut backend = RealWin32::new();
        let stamp = backend.stamp_window(hwnd).unwrap();
        assert_eq!(backend.stamp_window(hwnd), Some(stamp));
        assert_eq!(backend.window_stamp(hwnd), Some(stamp));
        unsafe {
            DestroyWindow(window).unwrap();
        }
        assert_eq!(backend.window_stamp(hwnd), None);
    }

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

    #[test]
    fn deepest_level_title_is_checked() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_CHILD, WS_POPUP,
        };
        use windows::core::w;

        const TOKEN: &str = "AdFit NAS Advertisement";
        // 숨김 창 체인 5홉: top → mid ×4 → 토큰 리프. 화면에 보이지 않는다.
        let mut created = Vec::new();
        let result = (|| {
            let top = unsafe {
                CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    w!("chain-root"),
                    WS_POPUP,
                    0,
                    0,
                    10,
                    10,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .map_err(|e| e.to_string())?;
            created.push(top);
            let mut parent = top;
            for _ in 0..4 {
                parent = unsafe {
                    CreateWindowExW(
                        Default::default(),
                        w!("STATIC"),
                        w!("chain-mid"),
                        WS_CHILD,
                        0,
                        0,
                        10,
                        10,
                        Some(parent),
                        None,
                        None,
                        None,
                    )
                }
                .map_err(|e| e.to_string())?;
                created.push(parent);
            }
            let leaf = unsafe {
                CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    w!("AdFit NAS Advertisement"),
                    WS_CHILD,
                    0,
                    0,
                    10,
                    10,
                    Some(parent),
                    None,
                    None,
                    None,
                )
            }
            .map_err(|e| e.to_string())?;
            created.push(leaf);
            Ok::<_, String>(hwnd_to_i64(leaf))
        })();
        let root = created.first().map(|h| hwnd_to_i64(*h)).unwrap_or(0);
        let outcome = result.map(|_| {
            let backend = RealWin32::new();
            (
                backend.subtree_has_token_with_budget(root, TOKEN, 5, MAX_SUBTREE_VISITS),
                backend.subtree_has_token_with_budget(root, TOKEN, 4, MAX_SUBTREE_VISITS),
            )
        });
        for hwnd in created.into_iter().rev() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        let (deep, shallow) = outcome.expect("test windows must be creatable");
        // 리프가 최대 깊이에 있어도 제목을 검사하므로 토큰을 찾는다.
        // 구방식은 깊이 0 노드를 검사 없이 `Some(false)`로 오보고했다.
        assert_eq!(deep, Some(true));
        // 깊이가 모자라면 찾지 못한다 (잘못된 완성이 아님을 확인).
        assert_eq!(shallow, Some(false));
    }
}
