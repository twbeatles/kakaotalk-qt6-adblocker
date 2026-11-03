//! Win32 관찰 어댑터 트레이트: 실제 구현(`real`)과 테스트용 모의(`fake`).
//!
//! 콜백 값은 최종 사실이 아니라 재스냅샷 트리거로만 사용한다.

use qt6_core::WindowNode;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Win32Error {
    #[error("observation incomplete: {0}")]
    Incomplete(String),
    #[error("window gone: hwnd={0}")]
    Gone(i64),
    #[error("action failed: hwnd={0} op={1}")]
    ActionFailed(i64, &'static str),
    #[error("unsupported platform")]
    UnsupportedPlatform,
}

/// Win32 후면 트레이트. `hide`/`show`는 안전 게이트 통과 후에만 호출된다.
pub trait Win32Backend {
    fn enum_top_windows(&self) -> Vec<i64>;
    fn window_detail(&self, hwnd: i64) -> Option<WindowNode>;
    fn child_windows(&self, hwnd: i64) -> Vec<i64>;
    /// 서브트리에서 광고 토큰(예: "AdFit NAS Advertisement") 존재 여부.
    /// `None` = 불완전 관찰(열거 실패·타임아웃) → 호출자는 무조작.
    fn subtree_has_token(&self, hwnd: i64, token: &str, max_depth: usize) -> Option<bool>;
    fn hide_window(&mut self, hwnd: i64) -> Result<(), Win32Error>;
    fn show_window_noactivate(&mut self, hwnd: i64) -> Result<(), Win32Error>;
    fn is_window(&self, hwnd: i64) -> bool;
    fn window_pid(&self, hwnd: i64) -> Option<u32>;
    /// Stamp an OS window instance, not merely its reusable numeric HWND.
    /// Backends without this capability must refuse journalled mutations.
    fn stamp_window(&mut self, _hwnd: i64) -> Option<u64> {
        None
    }
    fn window_stamp(&self, _hwnd: i64) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_messages_carry_hwnd_and_operation() {
        assert_eq!(
            Win32Error::Incomplete("timeout".to_string()).to_string(),
            "observation incomplete: timeout"
        );
        assert_eq!(
            Win32Error::Gone(199652).to_string(),
            "window gone: hwnd=199652"
        );
        assert_eq!(
            Win32Error::ActionFailed(199652, "hide").to_string(),
            "action failed: hwnd=199652 op=hide"
        );
        assert_eq!(
            Win32Error::UnsupportedPlatform.to_string(),
            "unsupported platform"
        );
    }
}
