//! 런타임 파사드: 종료·프로파일·콘솔·인스턴스·타깃·정제·중단.

pub mod console;
pub mod exit;
pub mod instance;
pub mod profile;
pub mod redact;
pub mod suspend;
pub mod target;

pub use console::ensure_console;
pub use exit::exit_code_for;
pub use instance::guard_single_instance;
pub use profile::load_profile;
pub use redact::{effective_redact, mask_title, poll_rounds};
pub use suspend::next_suspend_state;
#[cfg(windows)]
pub use suspend::{
    WATCH_STOP, mark_watch_terminating, remaining_teardown_wait, watch_ctrl_handler,
};
pub use target::discover_target_pid;
#[cfg(windows)]
pub use target::session_target_pids;
#[cfg(windows)]
pub use target::{
    ObservedTarget, describe_observed, inspect_build, observe_build, observe_target_for_verify,
    quick_verify_build, reflow_image_pins, verify_current_build, verify_observed_build,
};
