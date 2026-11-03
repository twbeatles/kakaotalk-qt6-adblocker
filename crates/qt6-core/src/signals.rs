//! 신호 계산: 순수 함수, I/O 없음.

use crate::model::{AdSignals, WindowNode};

/// WS_EX_NOACTIVATE 비트.
pub const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

/// 하단 배너 기하학 허용치 (docs/ARCHITECTURE §2.2, UIA_WINDOW_TREE 실측).
pub const BANNER_HEIGHT_MIN: i32 = 110;
pub const BANNER_HEIGHT_MAX: i32 = 140;
pub const BANNER_BOTTOM_TOLERANCE: i32 = 16;

/// `^Qt6.*QWindowIcon$` 패턴과 동등한 검사 (regex 크레이트 없이).
pub fn class_is_qt_window(class_name: &str) -> bool {
    class_name.starts_with("Qt6") && class_name.ends_with("QWindowIcon")
}

/// 메인 창의 클라이언트 하단 125px 영역 일치 여부.
pub fn matches_bottom_geometry(node: &WindowNode, main: Option<&WindowNode>) -> bool {
    let Some(main) = main else { return false };
    if node.rect.is_empty() || main.rect.is_empty() {
        return false;
    }
    let bottom_dist = (i64::from(main.rect.bottom) - i64::from(node.rect.bottom)).abs();
    let height = node.rect.height();
    bottom_dist <= i64::from(BANNER_BOTTOM_TOLERANCE)
        && (BANNER_HEIGHT_MIN..=BANNER_HEIGHT_MAX).contains(&height)
}

/// 단일 창에 대한 신호 묶음 계산.
pub fn compute_signals(node: &WindowNode, main: Option<&WindowNode>) -> AdSignals {
    let (owner_is_main_kakao, matches_bottom_geometry) = match main {
        Some(main) => (
            node.owner == main.hwnd,
            matches_bottom_geometry(node, Some(main)),
        ),
        None => (false, false),
    };
    AdSignals {
        is_owned_popup: node.owner != 0,
        owner_is_main_kakao,
        class_is_qt_window: class_is_qt_window(&node.class_name),
        ex_style_has_noactivate: (node.ex_style & WS_EX_NOACTIVATE) != 0,
        has_adfit_child: node.has_adfit_child_known_true(),
        matches_bottom_geometry,
    }
}
