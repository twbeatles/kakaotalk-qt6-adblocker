//! 순수 데이터 모델: Win32 API·파일시스템 I/O 없음.
//!
//! `WindowNode`는 스냅샷 시점의 불완전 관찰을 타입으로 표현한다.
//! 텍스트 수집은 기본값이 아니며, 본 크레이트는 구조 신호만 다룬다.

use serde::{Deserialize, Serialize};

/// 화면 좌표계 픽셀 rect (가상 스크린 좌표, DPI 100% 기준 96dpi).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }
}

/// 단일 Win32 최상위 윈도우 스냅샷 노드.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowNode {
    pub hwnd: i64,
    pub pid: u32,
    pub class_name: String,
    pub title: String,
    pub visible: bool,
    pub rect: Rect,
    pub style: u32,
    pub ex_style: u32,
    /// 소유자 HWND. 0이면 소유자 없는 최상위 창.
    pub owner: i64,
    pub parent: i64,
    /// 직속 자식 HWND 목록(최상위 열거용; 비어 있을 수 있음).
    #[serde(default)]
    pub children: Vec<i64>,
    /// 서브트리 어딘가에 `AdFit NAS Advertisement` 자식이 존재하는지.
    /// 관찰이 불완전하면(열거 실패·타임아웃) `None` = unknown.
    #[serde(default)]
    pub has_adfit_child: Option<bool>,
}

impl WindowNode {
    /// 메인 카카오톡 창(보호 대상)인지: 소유자 없음 또는 제목이 '카카오톡'.
    pub fn is_main_window_candidate(&self) -> bool {
        self.owner == 0 || self.title == "카카오톡"
    }

    pub fn has_adfit_child_known_true(&self) -> bool {
        self.has_adfit_child == Some(true)
    }
}

/// 광고 판정 신호 묶음.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdSignals {
    pub is_owned_popup: bool,
    pub owner_is_main_kakao: bool,
    pub class_is_qt_window: bool,
    pub ex_style_has_noactivate: bool,
    pub has_adfit_child: bool,
    pub matches_bottom_geometry: bool,
}

impl AdSignals {
    /// 강한 신호가 모두 모였는지 (CONFIRMED 승격 조건).
    pub fn strong_count(&self) -> u8 {
        [
            self.owner_is_main_kakao,
            self.class_is_qt_window,
            self.ex_style_has_noactivate,
            self.has_adfit_child,
            self.matches_bottom_geometry,
        ]
        .iter()
        .filter(|v| **v)
        .count() as u8
    }
}

/// 판정 결과. `ConfirmedAd`만 은닉 후보가 될 수 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    Ignore,
    ObserveOnly,
    ConfirmedAd(i64),
    Unsupported,
}

impl Decision {
    pub fn hwnd(&self) -> Option<i64> {
        match self {
            Decision::ConfirmedAd(hwnd) => Some(*hwnd),
            _ => None,
        }
    }

    pub fn as_oracle_str(&self) -> &'static str {
        match self {
            Decision::Ignore => "IGNORE",
            Decision::ObserveOnly => "OBSERVE_ONLY",
            Decision::ConfirmedAd(_) => "CONFIRMED_AD",
            Decision::Unsupported => "UNSUPPORTED",
        }
    }
}

/// 제안 액션 (결정과 분리).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposedAction {
    None,
    HideIndependentWindow,
}

impl ProposedAction {
    pub fn as_oracle_str(&self) -> &'static str {
        match self {
            ProposedAction::None => "NONE",
            ProposedAction::HideIndependentWindow => "HIDE",
        }
    }
}
