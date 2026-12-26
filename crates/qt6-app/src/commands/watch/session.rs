//! 상주 세션 상태 (SRP: watch 루프의 가변 상태를 한 곳에 모은다).
//!
//! ISP: 라운드 단계(`super::round`)는 이 구조체의 좁은 메서드만 호출한다.
//!
//! SOLID 배치 (DIP · OCP):
//! - [`policy`]: 시작 정책·트레이 재시도 판정·종료 훅.
//! - [`begin`]: 초기 탐색·검증·후크·트레이 설치.
//! - [`lifecycle`]: 실행 중 드리프트·타깃 재탐색·정리.
//!
//! 기존 경로(`session::WatchSession`, `session::WAITING_STATUS` 등)는 그대로
//! 둔다: 아래 `pub use`가 공개 API를 보존하므로 호출부 수정이 필요 없다.

#![allow(dead_code)]

pub mod begin;
pub mod lifecycle;
pub mod policy;

// 퍼사드 안정층: bin-private 모듈에서는 cfg에 따라 미사용으로 보일 수 있어
// 재수출에만 `unused_imports`를 허용한다. 하위 모듈에는 전파되지 않는다.
#[allow(unused_imports)]
pub use policy::{WAITING_STATUS, resolve_apply_mode, retry_tray_with, tray_retry_due};

use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};
use qt6_core::LayoutProfile;
use qt6_engine::Engine;

/// 상주 루프의 모든 가변 상태. `run_watch`의 지역 변수 묶음이다.
pub struct WatchSession {
    pub pid: u32,
    pub start: u64,
    /// 사용자 의도: 차단(정리)을 원하는가. CLI·트레이 메뉴로만 바뀐다.
    /// 런타임 실패는 `layout_error`·`reflow_retry`로 표현하고 이 값을
    /// 건드리지 않는다 (시작프로그램 등록 등 영구 설정이 이 값을 따른다).
    pub apply_mode: bool,
    pub tray_mode: bool,
    pub suspended: bool,
    pub suspend_streak: u32,
    pub rounds: u64,
    pub tick_ms: u64,
    pub no_reflow: bool,
    pub last_full: Instant,
    pub last_drift_check: Instant,
    pub last_status: String,
    pub last_tooltip: String,
    pub layout_error: Option<String>,
    pub persistence_error: Option<String>,
    /// 마지막으로 보고한 후크 드롭 누적값 (증가분 계산용).
    pub last_dropped: usize,
    /// 관측된 라운드 최대 소요(ms). 시간 예산 진단용으로만 쓴다.
    pub max_round_ms: u128,
    pub engine: Engine,
    /// 타깃 재시작 시 정리된 구세대 보고. 종료 시 복원 보고에 합친다.
    pub retired: Vec<qt6_engine::RestoreRecord>,
    /// 최근 라운드 확정 광고 수 (트레이 표시용).
    pub confirmed_last: u32,
    /// 누적 은닉 수 (레거시 경로, 트레이 표시용).
    pub hidden_total: u32,
    /// 누적 복원 실패 수 (트레이 표시·초기화용).
    pub restore_failures: u32,
    /// 백그라운드 업데이트 확인 결과 수신단.
    pub update_check: Option<crossbeam_channel::Receiver<super::round::UpdateCheckResult>>,
    /// 마지막 확인에서 찾은 새 버전 (트레이 [업데이트 설치] 대상).
    pub update_available: Option<String>,
    /// 진행 중인 확인이 자동 확인인가 (새 버전이 없으면 풍선 없이 로그만).
    pub update_check_auto: bool,
    /// 이번 세션에서 미검증 빌드 자동 확인을 이미 했는가 (세션당 1회).
    pub auto_update_checked: bool,
    pub reflow: qt6_app::reflow::ReflowRuntime,
    /// 레이아웃 정리 실패 시 백오프 재시도 상태.
    pub reflow_retry: qt6_app::reflow::ReflowRetry,
    pub paths: qt6_app::config::RuntimePaths,
    pub profile: LayoutProfile,
    pub hook_events: Option<Receiver<qt6_win32::WinEvent>>,
    /// 로그인 직후 트레이 설치 실패 시 다음 재시도 시점. 성공·불필요 시 `None`.
    pub next_tray_retry: Option<Instant>,
    pub stop_tx: Sender<()>,
    pub tray: Option<(qt6_win32::TrayHandle, Receiver<qt6_win32::TrayCommand>)>,
    /// 시작시각을 읽지 못한다고 이미 알린 대상 PID (반복 알림 방지, ISSUE-036).
    pub unidentified_pid: Option<u32>,
    /// 트레이에서 시작한 설치 프로세스 (중복 실행 방지, ISSUE-040).
    pub update_installer: Option<super::round::UpdateInstaller>,
}

#[cfg(test)]
mod tests {
    use super::{resolve_apply_mode, tray_retry_due};

    #[test]
    fn tray_recovers_without_waiting_for_a_target() {
        let now = std::time::Instant::now();
        let mut tray = None;
        let mut next = Some(now);
        assert!(!super::retry_tray_with(&mut tray, &mut next, now, || false, || Ok(1)).unwrap());
        let due = next.unwrap();
        assert!(super::retry_tray_with(&mut tray, &mut next, due, || true, || Ok(1)).unwrap());
        assert_eq!(tray, Some(1));
        assert_eq!(next, None);
    }

    #[test]
    fn tray_sessions_follow_the_persisted_intent() {
        // 트레이: 영속 의도가 꺼져 있으면 기본 실행도 관찰로 시작한다.
        assert!(resolve_apply_mode(true, true, true));
        assert!(!resolve_apply_mode(true, true, false));
        // `--shadow`는 의도와 무관하게 관찰만 한다.
        assert!(!resolve_apply_mode(false, true, true));
        // 콘솔 실행은 명시한 CLI 그대로다.
        assert!(resolve_apply_mode(true, false, false));
        assert!(!resolve_apply_mode(false, false, true));
    }

    #[test]
    fn tray_retry_fires_once_due_then_reschedules() {
        use std::time::Duration;
        let now = std::time::Instant::now();
        assert!(!tray_retry_due(None, now));
        assert!(!tray_retry_due(Some(now + Duration::from_secs(60)), now));
        assert!(tray_retry_due(Some(now), now));
        assert!(tray_retry_due(
            Some(now.checked_sub(Duration::from_secs(1)).unwrap_or(now)),
            now
        ));
    }
}
