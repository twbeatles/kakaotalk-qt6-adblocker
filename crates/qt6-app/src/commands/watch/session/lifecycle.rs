//! 상주 세션 생명주기 (SRP: 실행 중 타깃·후크·드리프트 관리만 담당).
//!
//! 시작(`begin`)과 시작 정책(`policy`)은 건드리지 않는다. 주기 검사·
//! 타깃 재탐색·정리가 이 모듈의 전부다.

use super::WatchSession;
use super::policy::{UNVERIFIED_BUILD_STATUS, WAITING_STATUS, on_end_session, retry_tray_with};

#[cfg(windows)]
fn same_known_generation(tracked_start: u64, observed_start: u64) -> bool {
    tracked_start != 0 && observed_start == tracked_start
}

/// 재식별 후 `layout_error` 전이 (순수 함수: 회귀 테스트용).
///
/// 구세대 헬퍼 정지가 실패하면 그 오류를 새 세대에도 보고하고, 성공하면 새
/// 세대는 깨끗하게 시작한다. 이전 세대의 정리 성공은 다음 라운드의 정리
/// 성공(`reflow_step`의 `on_success`)이 지운다.
#[cfg(windows)]
fn reidentified_layout_error(stop_result: &Result<(), String>) -> Option<String> {
    stop_result.as_ref().err().cloned()
}

impl WatchSession {
    /// 레이아웃 헬퍼에 복원을 요청하고 기다린다. 대기(최대 15초) 동안에도
    /// 트레이 메시지를 펌프해 메뉴·아이콘이 멈추지 않게 한다.
    #[cfg(windows)]
    pub fn stop_reflow(&mut self) -> Result<(), String> {
        let tray = &self.tray;
        self.reflow.stop_with_budget(
            crate::runtime::remaining_teardown_wait(),
            || {
                if let Some((t, _)) = tray {
                    t.pump();
                }
            },
            crate::runtime::remaining_teardown_wait,
        )
    }

    /// 로그인 직후 탐색기가 늦게 뜨면 트레이 설치가 실패한다. 실패를
    /// 확정하지 않고 셸이 준비되는 대로 다시 등록해 "실행 중인데 아이콘이
    /// 없음" 상태를 없앤다. 성공·불필요 시 재시도를 멈춘다.
    #[cfg(windows)]
    pub fn retry_tray_install_if_due(&mut self) {
        if !self.tray_mode {
            return;
        }
        let result = retry_tray_with(
            &mut self.tray,
            &mut self.next_tray_retry,
            std::time::Instant::now(),
            qt6_win32::tray::shell::shell_tray_present,
            || qt6_win32::TrayHandle::install("카카오톡 Qt6 광고 차단기"),
        );
        match result {
            Ok(true) => {
                qt6_win32::set_end_session_handler(on_end_session);
                if let Some((tray, _)) = &self.tray {
                    tray.notify_with(
                        qt6_win32::NotifyLevel::Background,
                        "카카오톡 Qt6 광고 차단기",
                        &self.last_status,
                    );
                }
                qt6_app::log::log_event(&self.paths.log_file, "tray installed late");
            }
            Err(error) => qt6_app::log::log_event(
                &self.paths.log_file,
                &format!("tray install failed: {error}"),
            ),
            Ok(false) => {}
        }
    }

    /// 주기적 드리프트 검사. 불일치 시 observe-only로 고정하고,
    /// 일시적 실패는 연속 3회 성공 시 해제한다 (영구 고착 방지).
    #[cfg(windows)]
    pub fn check_drift(&mut self) {
        if self.last_drift_check.elapsed().as_secs() < 30 {
            return;
        }
        self.last_drift_check = std::time::Instant::now();
        // 평소에는 가벼운 변경 감지로 1초대 차단을 피한다. 실패 의심 시에만
        // 전체 검증(서명 포함)으로 확정한다 (일시 읽기 오류 오판 방지).
        let verified = if crate::runtime::quick_verify_build(&self.profile, self.pid) {
            true
        } else {
            crate::runtime::verify_current_build(&self.profile, self.pid)
        };
        let (next_suspended, next_streak) =
            crate::runtime::next_suspend_state(self.suspended, self.suspend_streak, verified);
        if next_suspended && !self.suspended {
            let _ = self.stop_reflow();
            println!("watch: build drift detected — suspending mutations");
            self.announce_unverified_build();
        }
        if !next_suspended && self.suspended {
            println!("watch: build re-verified (3 consecutive passes) — resuming");
        }
        self.suspended = next_suspended;
        self.suspend_streak = next_streak;
    }

    /// PID 재확인: 프로세스 재시작 시 타깃을 다시 찾는다.
    /// 반환 `true`면 타깃이 사라져 루프를 종료해야 한다.
    #[cfg(windows)]
    pub fn refresh_target_on_restart(&mut self) -> bool {
        self.refresh_target_with(
            |pid| qt6_win32::process_start_time(pid).unwrap_or(0),
            crate::runtime::discover_target_pid,
        )
    }

    /// 시작시각 조회(`0` = 읽지 못함)와 대상 탐색을 주입받는 본체.
    #[cfg(windows)]
    fn refresh_target_with(
        &mut self,
        start_of: impl Fn(u32) -> u64,
        discover: impl Fn() -> Option<u32>,
    ) -> bool {
        use crossbeam_channel::bounded;

        let cur_start = start_of(self.pid);
        if same_known_generation(self.start, cur_start) {
            return false;
        }
        let found = discover();
        // 시작시각을 읽지 못하는 같은 대상은 이미 관찰 모드로 멈추고 알렸다.
        // 읽을 수 있게 되거나 대상이 바뀔 때까지 되풀이하지 않는다 (ISSUE-036).
        if cur_start == 0 && found == Some(self.pid) && self.unidentified_pid == found {
            return false;
        }
        self.unidentified_pid = None;
        if found.is_none() && self.tray_mode {
            if self.pid != 0 {
                self.release_target();
                let _ = self.stop_tx.try_send(());
                self.hook_events = None;
            }
            self.pid = 0;
            self.start = 0;
            self.suspended = true;
            self.last_status = WAITING_STATUS.to_string();
            return false;
        }
        match found {
            Some(p) => {
                if p != self.pid {
                    println!(
                        "watch: target restarted (old pid={} new pid={p}); re-identifying",
                        self.pid
                    );
                    // 구 후크는 죽은 pid에 묶여 있으므로 스레드를 멈추고
                    // 새 pid에 다시 건다. 실패하면 주기 재평가 폴백.
                    let _ = self.stop_tx.try_send(());
                    let (new_stop_tx, new_stop_rx) = bounded::<()>(1);
                    self.stop_tx = new_stop_tx;
                    self.hook_events = qt6_win32::spawn_hook_thread(p, 256, new_stop_rx);
                    if self.hook_events.is_none() {
                        println!(
                            "warning: WinEventHook unavailable; falling back to periodic polling"
                        );
                    }
                    self.pid = p;
                }
                self.start = start_of(self.pid);
                self.unidentified_pid = (self.start == 0).then_some(self.pid);
                // 구세대 저널 정리: 현 세대가 복원할 수 없는 항목은 종료하고
                // 보고는 teardown에 합친다. 살아 있는 다른 카카오톡의 기록은
                // 남긴다 (ISSUE-039).
                let live = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE);
                let retired = self
                    .engine
                    .prepare_generation(self.pid, self.start, live.as_ref());
                if !retired.is_empty() {
                    println!(
                        "watch: retired {} stale journal entries from previous generation",
                        retired.len()
                    );
                    self.retired.extend(retired);
                }
                // 구세대 헬퍼 정지 실패는 새 세대에도 보고한다: 복원 미확인을
                // 조용히 지우지 않는다 (ISSUE-030). 다음 정리 성공 때 지워진다.
                // (`plan.rs`의 메뉴 경로와 같은 "stop 오류는 버리지 않는다" 규칙.)
                self.layout_error = reidentified_layout_error(&self.stop_reflow());
                // 새 세대는 실패 이력 없이 시작한다 (사용자 의도는 유지).
                self.reflow_retry.reset();
                self.engine.reset_respawn_circuit();
                self.suspended = !crate::runtime::verify_current_build(&self.profile, self.pid);
                self.suspend_streak = 0;
                self.last_drift_check = std::time::Instant::now();
                qt6_app::log::log_event(
                    &self.paths.log_file,
                    &format!(
                        "target re-identified pid={} verified={}",
                        self.pid, !self.suspended
                    ),
                );
                if self.suspended {
                    // 재시작 사유가 카카오톡 자체 업데이트면 해시 핀이 깨진다.
                    // 과거에는 여기서 아무 기록 없이 관찰 모드로 빠져 "재부팅
                    // 뒤 차단이 안 된다"로만 보였다.
                    self.announce_unverified_build();
                } else if self.last_status == WAITING_STATUS {
                    self.last_status = "감시 시작".to_string();
                }
                false
            }
            None => {
                println!("watch: target exited; restoring and stopping");
                true
            }
        }
    }

    /// 미검증 빌드로 관찰 모드에 들어갔음을 로그·툴팁·풍선에 알린다.
    #[cfg(windows)]
    pub(crate) fn announce_unverified_build(&mut self) {
        self.last_status = UNVERIFIED_BUILD_STATUS.to_string();
        // 지문(파일명·해시·서명자)을 남긴다: 새 카카오톡 릴리스의 핀 후보가 된다.
        // 자동 신뢰는 하지 않는다 (서명자 신뢰 판정은 verifier가 수행).
        let observed = crate::runtime::observe_build(self.pid)
            .map(|o| crate::runtime::describe_observed(&o))
            .unwrap_or_else(|| "identity unavailable".to_string());
        qt6_app::log::log_event(
            &self.paths.log_file,
            &format!(
                "unverified build pid={}: {observed} — observe only",
                self.pid
            ),
        );
        if let Some((t, _)) = &self.tray {
            t.warn("카카오톡 Qt6 광고 차단기", UNVERIFIED_BUILD_STATUS);
        }
        super::super::round::auto_check_update_for_unverified(self);
    }

    /// 타깃이 사라졌을 때: 레이아웃 헬퍼를 정리하고 죽은 세대의 저널을
    /// 닫은 뒤 대기 상태를 표시한다.
    #[cfg(windows)]
    fn release_target(&mut self) {
        let _ = self.stop_reflow();
        if let Some(live) = qt6_win32::try_process_ids(qt6_win32::KAKAO_QT6_EXE) {
            let pruned = self.engine.prepare_generation(0, 0, Some(&live));
            if !pruned.is_empty() {
                self.retired.extend(pruned);
                super::super::round::persist_journal(self);
            }
        }
        self.confirmed_last = 0;
        self.last_status = WAITING_STATUS.to_string();
        super::super::round::sync_tooltip(self);
        if let Some((t, _)) = &self.tray {
            t.notify_with(
                qt6_win32::NotifyLevel::Background,
                "카카오톡 Qt6 광고 차단기",
                "카카오톡이 종료됨: 다시 실행되면 이어서 차단합니다",
            );
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn first_reliable_creation_time_requires_reidentification() {
        assert!(!same_known_generation(0, 0));
        assert!(!same_known_generation(0, 99));
        assert!(!same_known_generation(99, 0));
        assert!(!same_known_generation(99, 100));
        assert!(same_known_generation(99, 99));
    }

    /// 입력 조건: 같은 PID의 시작시각을 계속 읽지 못한다. 기대 결과: 알림
    /// 1회, 관찰 모드 유지. 읽게 되면 바로 다시 식별한다 (ISSUE-036).
    #[test]
    fn unreadable_target_is_announced_once_until_it_becomes_readable() {
        // 존재할 수 없는 PID: 실제 프로세스를 검증·후크하지 않는다.
        const PID: u32 = u32::MAX - 3;
        let mut session = crate::commands::watch::round::tests::idle_session();
        session.pid = PID;
        session.apply_mode = true;
        let count = |session: &WatchSession, needle: &str| {
            std::fs::read_to_string(&session.paths.log_file)
                .unwrap_or_default()
                .matches(needle)
                .count()
        };
        for _ in 0..4 {
            assert!(!session.refresh_target_with(|_| 0, || Some(PID)));
            assert!(session.suspended, "식별할 수 없는 대상은 변경하지 않는다");
        }
        assert_eq!(count(&session, "unverified build"), 1);
        assert_eq!(count(&session, "target re-identified"), 1);
        assert!(session.engine.journal.pending().is_empty());

        assert!(!session.refresh_target_with(|_| 77, || Some(PID)));
        assert_eq!(session.start, 77);
        assert_eq!(count(&session, "target re-identified"), 2);
        assert_eq!(session.unidentified_pid, None);
        let _ = std::fs::remove_dir_all(&session.paths.appdata_dir);
    }

    #[test]
    fn reidentified_generation_keeps_stop_failure() {
        // 구세대 정지 실패는 새 세대의 layout_error에 남는다 (ISSUE-030).
        assert_eq!(reidentified_layout_error(&Ok(())), None);
        assert_eq!(
            reidentified_layout_error(&Err("복원 미확인".to_string())),
            Some("복원 미확인".to_string())
        );
    }
}
