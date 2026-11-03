//! 테스트용 인메모리 모의 Win32 후면. Win32 API 없이 100% 동작한다.

use std::collections::{HashMap, HashSet};

use qt6_core::WindowNode;

use super::api::{Win32Backend, Win32Error};

#[derive(Debug, Clone)]
struct FakeWindow {
    node: WindowNode,
    /// 자식 HWND → 제목 (AdFit 토큰 탐지용 얕은 트리).
    child_titles: Vec<(i64, String)>,
    gone: bool,
    stamp: Option<u64>,
}

impl FakeWindow {
    fn subtree_has(&self, token: &str) -> bool {
        if self.node.title.contains(token) {
            return true;
        }
        self.child_titles.iter().any(|(_, t)| t.contains(token))
    }
}

/// 인메모리 가짜 Win32.
#[derive(Debug, Default)]
pub struct FakeWin32 {
    windows: HashMap<i64, FakeWindow>,
    pub hidden: HashSet<i64>,
    pub hide_calls: u32,
    pub show_calls: u32,
}

impl FakeWin32 {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_window(&mut self, node: WindowNode, child_titles: Vec<(i64, String)>) {
        self.windows.insert(
            node.hwnd,
            FakeWindow {
                node,
                child_titles,
                gone: false,
                stamp: None,
            },
        );
    }

    pub fn mark_gone(&mut self, hwnd: i64) {
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.gone = true;
        }
    }

    pub fn is_hidden(&self, hwnd: i64) -> bool {
        self.hidden.contains(&hwnd)
    }
}

impl Win32Backend for FakeWin32 {
    fn stamp_window(&mut self, hwnd: i64) -> Option<u64> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let window = self.windows.get_mut(&hwnd)?;
        if window.gone {
            return None;
        }
        Some(
            *window
                .stamp
                .get_or_insert_with(|| NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
        )
    }

    fn window_stamp(&self, hwnd: i64) -> Option<u64> {
        self.windows.get(&hwnd).filter(|w| !w.gone)?.stamp
    }
    fn enum_top_windows(&self) -> Vec<i64> {
        self.windows
            .iter()
            .filter(|(_, w)| !w.gone && w.node.parent == 0)
            .map(|(hwnd, _)| *hwnd)
            .collect()
    }

    fn window_detail(&self, hwnd: i64) -> Option<WindowNode> {
        let w = self.windows.get(&hwnd)?;
        if w.gone {
            return None;
        }
        let mut node = w.node.clone();
        node.visible = !self.hidden.contains(&hwnd);
        Some(node)
    }

    fn child_windows(&self, hwnd: i64) -> Vec<i64> {
        self.windows
            .get(&hwnd)
            .map(|w| w.child_titles.iter().map(|(h, _)| *h).collect())
            .unwrap_or_default()
    }

    fn subtree_has_token(&self, hwnd: i64, token: &str, _max_depth: usize) -> Option<bool> {
        let w = self.windows.get(&hwnd)?;
        if w.gone {
            return None;
        }
        Some(w.subtree_has(token))
    }

    fn hide_window(&mut self, hwnd: i64) -> Result<(), Win32Error> {
        let w = self.windows.get(&hwnd).ok_or(Win32Error::Gone(hwnd))?;
        if w.gone {
            return Err(Win32Error::Gone(hwnd));
        }
        self.hide_calls += 1;
        self.hidden.insert(hwnd);
        Ok(())
    }

    fn show_window_noactivate(&mut self, hwnd: i64) -> Result<(), Win32Error> {
        if !self.windows.contains_key(&hwnd) {
            return Err(Win32Error::Gone(hwnd));
        }
        self.show_calls += 1;
        self.hidden.remove(&hwnd);
        Ok(())
    }

    fn is_window(&self, hwnd: i64) -> bool {
        self.windows.get(&hwnd).map(|w| !w.gone).unwrap_or(false)
    }

    fn window_pid(&self, hwnd: i64) -> Option<u32> {
        self.windows.get(&hwnd).map(|w| w.node.pid)
    }
}
