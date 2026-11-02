//! 명령 파사드 (OCP: 새 명령은 모듈 추가 + `main` 분기 한 줄로 확장).
//!
//! 각 명령은 단일 책임(SRP)을 가지며, 진입 시그니처는 `run_*`로 통일한다.

pub mod apply;
pub mod dump_tree;
pub mod inspect;
pub mod restore;
pub mod self_check;
pub mod shadow;
pub mod startup;
pub mod stop;
pub mod update_cmd;
pub mod watch;

pub use apply::run_apply;
pub use dump_tree::run_dump_tree;
pub use inspect::run_inspect;
pub use restore::run_restore;
pub use self_check::run_self_check;
pub use shadow::run_shadow;
pub use startup::run_startup;
pub use stop::run_stop;
pub use update_cmd::{RESUME_DELAY_ENV, run_check_update, run_update};
pub use watch::run_watch;
