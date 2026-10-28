//! `qt6-core`: 순수 평가·신호 판정·데이터 모델 (I/O 없음).

pub mod evaluate;
pub mod graph;
pub mod model;
pub mod profile;
pub mod signals;

pub use evaluate::{
    evaluate_main_view_resize_request, evaluate_snapshot, evaluate_uia_only_element,
    evaluate_window, evaluate_with_profile, find_main_window, is_safe_to_hide, proposed_action,
};
pub use graph::{WindowGraph, AD_TOKENS, HOST_FRAME_TOKENS};
pub use model::{AdSignals, Decision, ProposedAction, Rect, WindowNode};
pub use profile::{pattern_matches, BottomBannerRule, LayoutProfile};
pub use signals::{
    class_is_qt_window, compute_signals, matches_bottom_geometry, BANNER_BOTTOM_TOLERANCE,
    BANNER_HEIGHT_MAX, BANNER_HEIGHT_MIN, WS_EX_NOACTIVATE,
};
