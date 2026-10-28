//! CLI 파사드: 인수 정의 + 모드 정책.

pub mod args;
pub mod modes;

pub use args::Cli;
pub use modes::{normalize_default_mode, should_enter_tray};
