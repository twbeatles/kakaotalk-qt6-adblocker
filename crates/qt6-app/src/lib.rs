//! `qt6-app` 라이브러리 루트: 설정·업데이트 클라이언트.

pub mod config;
pub mod exit_report;
pub mod log;
#[cfg(windows)]
pub mod reflow;
pub mod settings;
pub mod update;
