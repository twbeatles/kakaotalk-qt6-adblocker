//! 순수 판정 로직. I04/I05/I06/I07 안전 불변조건을 코드로 강제한다.

use crate::model::{Decision, ProposedAction, WindowNode};
use crate::signals::{BANNER_BOTTOM_TOLERANCE, compute_signals};

/// 단일 창 판정.
///
/// 가드 순서 (하나라도 해당하면 즉시 `Ignore`, 약한 신호로 승격 금지):
/// - I04: 소유자가 없거나(`owner == 0`) 제목이 '카카오톡'이면 메인/정상 UI이므로 은닉 불가.
/// - I06: `has_adfit_child == None`(불완전 관찰)이면 강한 판정 불가.
/// - I07: 복합 강한 신호 5종이 모두 모여야 `ConfirmedAd`.
/// - 그 외 의심스러운 owned 팝업은 `ObserveOnly`(DETECTION_ONLY).
pub fn evaluate_window(node: &WindowNode, main: Option<&WindowNode>) -> Decision {
    // I04 NormalViewNoTouch.
    if node.owner == 0 || node.title == "카카오톡" {
        return Decision::Ignore;
    }

    let signals = compute_signals(node, main);

    // 강한 신호 5종 복합 (FEASIBILITY §2: GW_OWNER + AdFit 자식 + Qt클래스 + NOACTIVATE + 하단 기하학).
    if signals.owner_is_main_kakao
        && signals.class_is_qt_window
        && signals.ex_style_has_noactivate
        && signals.has_adfit_child
        && signals.matches_bottom_geometry
    {
        return Decision::ConfirmedAd(node.hwnd);
    }

    // 약한/불완전 신호는 관찰만 (I05/I06/I07).
    if signals.owner_is_main_kakao
        && (signals.class_is_qt_window
            || signals.has_adfit_child
            || signals.matches_bottom_geometry)
    {
        return Decision::ObserveOnly;
    }

    Decision::Ignore
}

/// UIA 단독 요소(독립 HWND 없음)는 항상 관찰만. I05 UiaOnlyNoTouch.
pub fn evaluate_uia_only_element() -> Decision {
    Decision::ObserveOnly
}

/// 메인뷰 내부 리사이징 요청은 원천 배제. UNSUPPORTED.
pub fn evaluate_main_view_resize_request() -> Decision {
    Decision::Unsupported
}

/// 판정에 대응하는 제안 액션.
pub fn proposed_action(decision: Decision) -> ProposedAction {
    match decision {
        Decision::ConfirmedAd(_) => ProposedAction::HideIndependentWindow,
        _ => ProposedAction::None,
    }
}

/// 판정 대상을 실제로 숨겨도 되는지 (오라클 `is_safe_to_hide`와 동일 의미).
pub fn is_safe_to_hide(decision: Decision) -> bool {
    matches!(decision, Decision::ConfirmedAd(_))
}

/// 프로파일 규칙 기반 판정 (`profiles/*.json`의 `bottom_banner` 규칙).
///
/// `evaluate_window`의 하드코딩 임계값을 프로파일 값으로 대체한다.
/// 불완전 관찰(소유자·메인·AdFit 증거 없음)에서는 강한 판정을 내지 않는다.
pub fn evaluate_with_profile(
    node: &WindowNode,
    main: Option<&WindowNode>,
    owner_node: Option<&WindowNode>,
    rule: &crate::BottomBannerRule,
) -> Decision {
    if rule.validate().is_err() {
        return Decision::Unsupported;
    }
    // I04 NormalViewNoTouch (프로파일과 무관하게 항상 적용).
    if node.owner == 0 || node.title == "카카오톡" {
        return Decision::Ignore;
    }

    let owner_ok = match (main, owner_node) {
        (Some(main), Some(owner)) => {
            node.owner == main.hwnd
                && owner.hwnd == main.hwnd
                && owner.title == rule.owner_title
                && crate::profile::pattern_matches(&rule.owner_class_pattern, &owner.class_name)
        }
        _ => false,
    };
    let class_ok = crate::profile::pattern_matches(&rule.target_class_pattern, &node.class_name);
    let title_ok = node.title == rule.window_title;
    let ex_ok = (node.ex_style & rule.required_ex_style_mask) == rule.required_ex_style_mask;
    let (hmin, hmax) = rule.expected_height_range;
    let height = node.rect.height();
    let geometry_ok = match main {
        Some(main) => {
            !node.rect.is_empty()
                && !main.rect.is_empty()
                && (i64::from(main.rect.bottom) - i64::from(node.rect.bottom)).abs()
                    <= i64::from(BANNER_BOTTOM_TOLERANCE)
                && (hmin..=hmax).contains(&height)
        }
        None => false,
    };
    let child_ok = node.has_adfit_child_known_true();

    if owner_ok && class_ok && title_ok && ex_ok && geometry_ok && child_ok {
        return Decision::ConfirmedAd(node.hwnd);
    }
    // 약한 신호는 관찰만 (I05/I06/I07).
    if owner_ok && (class_ok || title_ok || geometry_ok || child_ok) {
        return Decision::ObserveOnly;
    }
    Decision::Ignore
}

/// 전체 스냅샷 평가. 입력 순서와 무관하게 동일한 (hwnd, decision) 집합을 반환한다. (P1 순서 불변)
pub fn evaluate_snapshot(
    windows: &[WindowNode],
    main: Option<&WindowNode>,
) -> Vec<(i64, Decision)> {
    let mut out: Vec<(i64, Decision)> = windows
        .iter()
        .map(|w| (w.hwnd, evaluate_window(w, main)))
        .collect();
    out.sort_by_key(|(hwnd, _)| *hwnd);
    out
}

/// 메인 창 탐색: 소유자 없고 제목이 '카카오톡'이며 Qt 클래스인 최상위 창.
pub fn find_main_window(windows: &[WindowNode]) -> Option<&WindowNode> {
    windows.iter().find(|w| {
        w.owner == 0 && w.title == "카카오톡" && crate::signals::class_is_qt_window(&w.class_name)
    })
}
