//! 라운드 단계 (SRP: 한 틱의 입력·판정·적용을 작은 단위로 나눈다).
//!
//! ISP: 각 함수는 세션의 좁은 부분만 만진다. 호출 순서(오케스트레이션)는
//! `super::run_watch`가 소유한다.
//!
//! SOLID 배치 (DIP · OCP):
//! - [`intent`]: 사용자 의도 영속화·저널 저장 (유일한 쓰기 통로).
//! - [`wait`]: 이벤트 대기·디바운스.
//! - [`menu`]: 트레이 메뉴 수집·배분.
//! - [`plan`]: 라운드 적용 계획.
//! - [`reflow_step`]: 레이아웃 리플로우 적용.
//! - [`legacy`]: 레거시 외부 은닉 경로.
//! - [`shadow`]: 관찰 전용 경로.
//! - [`tray_sync`]: 트레이 표시 스냅샷·툴팁 동기화.
//! - [`update_round`]: 백그라운드 업데이트 확인·설치 메뉴.
//!
//! 기존 경로(`super::round::X`)는 그대로 둔다: 아래 `pub use`가 공개 API를
//! 보존하므로 호출부 수정이 필요 없다.

#![allow(dead_code)]

pub mod intent;
pub mod legacy;
pub mod menu;
pub mod plan;
pub mod reflow_step;
pub mod shadow;
#[cfg(all(test, windows))]
pub mod tests;
pub mod tray_sync;
pub mod update_round;
pub mod wait;

// 퍼사드 안정층: bin-private 모듈에서는 cfg에 따라 미사용으로 보일 수 있어
// 재수출에만 `unused_imports`를 허용한다. 하위 모듈에는 전파되지 않는다.
#[allow(unused_imports)]
pub use intent::{persist_journal, set_blocking_intent};
#[allow(unused_imports)]
pub use legacy::run_legacy_apply_step;
#[allow(unused_imports)]
pub use menu::{
    MenuFlags, RELEASES_URL, dispatch_menu, enable_blocking_verified, handle_menu_open_logs,
    handle_menu_open_releases, handle_menu_reset_failures, handle_menu_restore,
    handle_menu_startup, handle_menu_toggle_enabled, pump_tray,
};
#[allow(unused_imports)]
pub use plan::{RoundPlan, plan_round, process_menu};
#[allow(unused_imports)]
pub use reflow_step::{record_reflow_failure, run_reflow_step};
#[allow(unused_imports)]
pub use shadow::run_shadow_step;
#[allow(unused_imports)]
pub use tray_sync::{dropped_delta, sync_tooltip, tray_notice, tray_snapshot};
#[allow(unused_imports)]
pub use update_round::{
    UpdateCheckResult, UpdateInstaller, auto_check_update_for_unverified, handle_menu_check_update,
    poll_update_result,
};
#[allow(unused_imports)]
pub use wait::{FALLBACK_IDLE_MS, wait_for_event};

#[allow(unused_imports)]
pub(crate) use menu::{handle_menu_open_logs_with, handle_menu_open_releases_with};
#[allow(unused_imports)]
pub(crate) use plan::plan_round_with;
#[allow(unused_imports)]
pub(crate) use update_round::{handle_menu_install_update_with, spawn_update_process};
