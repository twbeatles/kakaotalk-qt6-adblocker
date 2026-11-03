//! 라운드 적용 계획 (SRP: 이번 틱에 적용할지 판정만 담당).
//!
//! 메뉴 클릭 순서 보존·검증 분기가 이 모듈의 전부다. 실제 적용·관찰·표시는
//! 다른 모듈이 소유한다 (OCP).

use super::super::session::WatchSession;
use super::intent::set_blocking_intent;
use super::menu::{MenuFlags, dispatch_menu, handle_menu_restore};

/// 한 라운드의 적용 계획.
#[cfg(windows)]
pub struct RoundPlan {
    pub do_apply: bool,
    pub menu_round: bool,
}

/// Preserve click order and repeated toggles; coalesce only the final UI apply.
#[cfg(windows)]
pub fn process_menu(
    session: &mut WatchSession,
    menu: MenuFlags,
    open: fn(&str) -> bool,
) -> RoundPlan {
    let menus = if menu.ordered.is_empty() {
        vec![menu]
    } else {
        menu.ordered
            .into_iter()
            .map(MenuFlags::for_command)
            .collect()
    };
    let mut explicit = false;
    for menu in menus {
        dispatch_menu(session, &menu, open);
        if session.pid == 0 {
            if menu.restore {
                set_blocking_intent(session, false);
            }
            if menu.apply {
                set_blocking_intent(session, true);
            }
        } else if menu.restore {
            handle_menu_restore(session);
        }
        if menu.restore || menu.toggle_enabled {
            explicit = false;
        }
        if menu.apply && session.pid != 0 {
            explicit = plan_round(session, true).menu_round;
        }
    }
    let mut plan = plan_round(session, false);
    plan.menu_round = explicit && plan.do_apply;
    plan
}

/// 트레이 메뉴 1회 적용(명시적 승인 — 검증·게이트는 그대로)을 반영해
/// 이번 라운드의 적용 여부를 결정한다.
#[cfg(windows)]
pub fn plan_round(session: &mut WatchSession, menu_apply: bool) -> RoundPlan {
    plan_round_with(session, menu_apply, crate::runtime::verify_current_build)
}

#[cfg(windows)]
pub(crate) fn plan_round_with(
    session: &mut WatchSession,
    menu_apply: bool,
    verify: impl FnOnce(&qt6_core::LayoutProfile, u32) -> bool,
) -> RoundPlan {
    let mut menu_round = false;
    if menu_apply {
        if session.suspended {
            session.last_status = "검증 대기 중: 적용 보류".to_string();
            if let Some((t, _)) = &session.tray {
                t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
            }
        } else if !verify(&session.profile, session.pid) {
            session.last_status = "빌드 검증 실패: 적용 보류".to_string();
            if let Some((t, _)) = &session.tray {
                t.notify("카카오톡 Qt6 광고 차단기", &session.last_status);
            }
            session.suspended = true;
            session.suspend_streak = 0;
        } else {
            // 명시적 재적용: 실패 이력·백오프·차단기 래치 없이 바로 다시 시도한다.
            session.engine.reset_respawn_circuit();
            set_blocking_intent(session, true);
            session.layout_error = None;
            session.reflow_retry.reset();
            menu_round = true;
        }
    }
    RoundPlan {
        do_apply: session.apply_mode && !session.suspended && session.pid != 0,
        menu_round,
    }
}
