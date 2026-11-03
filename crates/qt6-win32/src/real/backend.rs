//! 실제 Win32 후면 (SRP: `Win32Backend` 최소 액션 구현만 담당).
//!
//! 읽기 전용 열거 + `SW_HIDE`/`SW_SHOWNA` 최소 액션만 제공한다.
//! 트리 구성·텍스트 판정은 형제 모듈에 위임한다 (DIP).

use qt6_core::WindowNode;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindow, SW_HIDE, SW_SHOWNA, ShowWindow,
};

use super::super::api::{Win32Backend, Win32Error};
use super::handles::{enum_tops_proc, i64_to_hwnd};
use super::tree::{MAX_SUBTREE_VISITS, child_list, detail_of, subtree_title_match};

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
    super::super::process::try_process_ids(exe_name)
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
    use super::super::handles::hwnd_to_i64;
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
