//! 제어 상태 파일·비정상 종료 감지·잔재 정리 요청.
//!
//! SRP: `reflow-runtime/` 아래 `qt-reflow-state.json`의 읽기·판정과
//! 중지 요청 파일(`watch-stop.request`)의 확인만 담당한다. 헬퍼 기동·
//! 프로토콜·진단은 건드리지 않는다.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// 헬퍼가 복원할 것 없이 끝났음을 뜻하는 상태 (`reflow_proto.h`와 동기화).
/// 카카오톡이 Loader를 다시 만들어 우리 소유분이 사라졌다: 실패가 아니며
/// 즉시 새 Loader에 다시 적용한다.
pub const STATE_LOADER_REPLACED: &str = "LOADER_REPLACED";

/// 정상 종료로 보는 헬퍼 최종 상태. 이 외의 종료는 복원 미확인이다.
pub const CLEAN_FINAL_STATES: [&str; 3] = ["RESTORED", "TARGET_DETACHED", STATE_LOADER_REPLACED];

pub(crate) fn control_dir_for(appdata: &Path) -> PathBuf {
    appdata.join("reflow-runtime")
}

fn read_state_status(control_dir: &Path) -> Option<(String, String)> {
    let text = fs::read(control_dir.join("qt-reflow-state.json")).ok()?;
    let state: serde_json::Value = serde_json::from_slice(&text).ok()?;
    let session = state.get("session_id")?.as_str()?.to_string();
    let status = state.get("status")?.as_str()?.to_string();
    Some((session, status))
}

/// 이전 세션의 비정상 종료 흔적을 감지한다.
///
/// 제어 상태가 `APPLIED_EXPERIMENT`로 멈춰 있으면 이전 프로세스가 복원 없이
/// 죽은 것이다(정상 종료는 반드시 [`CLEAN_FINAL_STATES`] 중 하나를 남긴다).
/// 단일 인스턴스 가드가 살아있는 동시 실행을 막으므로, 이 흔적은 잔재다.
/// 반환값: 잔재 세션 id.
pub fn detect_unclean_shutdown(appdata: &Path) -> Option<String> {
    unclean_shutdown_info(appdata).map(|(session, _)| session)
}

/// 잔재 세션 id와 상태(`APPLIED_EXPERIMENT` 등)를 함께 돌려준다.
/// `--off`·`--restore-and-exit`이 `--stop`과 같은 문구로 보고하게 한다.
///
/// 알려진 정상 종료 상태만 깨끗함으로 본다. 미래 버전이 새 상태를 쓰면
/// 잔재로 취급한다 (fail-safe: 모르는 상태일수록 복원 확인이 우선이다).
pub fn unclean_shutdown_info(appdata: &Path) -> Option<(String, String)> {
    let control = control_dir_for(appdata);
    let Some((session, status)) = read_state_status(&control) else {
        return match fs::metadata(control.join("qt-reflow-state.json")) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            _ => Some((String::new(), "STATE_UNREADABLE".to_string())),
        };
    };
    if CLEAN_FINAL_STATES.contains(&status.as_str()) {
        None
    } else {
        Some((session, status))
    }
}

/// 상주 중지 요청 파일이 있는지. 초기화 대기 중에도 매 틱 확인해
/// `--stop` 반응성을 유지한다 (30초 대기에 갇히지 않는다).
pub fn stop_requested(appdata: &Path) -> bool {
    appdata.join(crate::config::WATCH_STOP_FILE).is_file()
}

/// 잔재 상태가 가리키는 카카오톡 PID (네이티브 헬퍼가 `target_pid`로 기록).
/// 필드가 없거나 상태 파일이 깨졌으면 `None` (PID 불명으로 취급).
pub fn stale_target_pid(appdata: &Path) -> Option<u32> {
    residue_target(appdata).map(|(pid, _)| pid)
}

fn residue_target(appdata: &Path) -> Option<(u32, Option<u64>)> {
    let text = fs::read(control_dir_for(appdata).join("qt-reflow-state.json")).ok()?;
    let state: serde_json::Value = serde_json::from_slice(&text).ok()?;
    let pid = u32::try_from(state.get("target_pid")?.as_u64()?).ok()?;
    let start = state
        .get("target_start")
        .and_then(serde_json::Value::as_u64)
        .filter(|&value| value != 0);
    Some((pid, start))
}

/// Remove a residue only after observing that the recorded process generation ended.
pub fn prune_superseded_stale_state(
    appdata: &Path,
    live: Option<&std::collections::HashSet<i64>>,
) -> bool {
    #[cfg(windows)]
    let start_time = qt6_win32::process_start_time;
    #[cfg(not(windows))]
    let start_time = |_| None;
    prune_stale_with(appdata, live, start_time)
}

fn prune_stale_with(
    appdata: &Path,
    live: Option<&std::collections::HashSet<i64>>,
    start_time: impl FnOnce(u32) -> Option<u64>,
) -> bool {
    let Some(live) = live else {
        return false;
    };
    let Some((pid, start)) = residue_target(appdata) else {
        if !live.is_empty() || !unclean_shutdown_info(appdata).is_some_and(|(id, _)| id.is_empty())
        {
            return false;
        }
        let path = control_dir_for(appdata).join("qt-reflow-state.json");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        return fs::rename(&path, path.with_extension(format!("corrupt-{stamp}.bak"))).is_ok();
    };
    let still_listed = live.contains(&i64::from(pid));
    let reused = start
        .zip(still_listed.then(|| start_time(pid)).flatten())
        .is_some_and(|(recorded, observed)| observed != 0 && recorded != observed);
    if still_listed && !reused {
        return false;
    }
    fs::remove_file(control_dir_for(appdata).join("qt-reflow-state.json")).is_ok()
}

/// 헬퍼가 스스로 끝내며 남긴 실패 상태 (홀딩 중인 헬퍼가 없다).
/// `APPLIED_EXPERIMENT`·`APPLY_PENDING`은 홀딩·적용 도중 끊긴 흔적이라 제외한다.
pub const SETTLED_FAILURE_STATES: [&str; 2] = ["RESTORE_FAILED", "REIDENTIFY_REQUIRED"];

/// 같은 카카오톡 세대(PID + 시작 시각)에 남은 확정 실패 잔재인가.
///
/// 절전 복귀·재로그인 뒤 카카오톡이 메인 콘텐츠를 다시 만들면 우리 Loader가
/// 사라진 채 복원이 거부되어 이 잔재가 남는다. 카카오톡 재시작까지 기다리지
/// 않고 재적용을 시도해도 안전하다: 헬퍼는 적용 전 inspect에서 Loader가 숨겨져
/// 있거나(소유권 없는 숨김) 후보가 모호하면 Qt 속성을 바꾸지 않고 거부하고,
/// 그때 이 잔재는 그대로 남는다. 재시도는 일반 백오프·한도를 따른다.
pub fn settled_failure_for_generation(appdata: &Path, pid: u32, start: u64) -> bool {
    let Some((_, status)) = unclean_shutdown_info(appdata) else {
        return false;
    };
    SETTLED_FAILURE_STATES.contains(&status.as_str())
        && start != 0
        && residue_target(appdata) == Some((pid, Some(start)))
}

/// Preserve an earlier recovery failure even after the child handle is gone.
pub fn confirm_restore(appdata: &Path, result: Result<(), String>) -> Result<(), String> {
    result.and_then(|()| match unclean_shutdown_info(appdata) {
        Some((_, status)) => Err(format!("레이아웃 복원을 확인하지 못했습니다 ({status})")),
        None => Ok(()),
    })
}

/// 리플로우 중단 파일의 레거시 내용. 수동 `--stop`·구버전과의 호환용
/// 브로드캐스트로, 세션과 무관하게 모든 홀더를 detach시킨다.
pub const REFLOW_STOP_LEGACY: &str = "restore-and-detach";

/// 세션 스코프 중단 요청 쓰기. 대상 세션의 헬퍼만 detach되며,
/// 세션을 모르면 레거시 브로드캐스트로 폴백한다.
pub fn write_stop_for_session(control_dir: &Path, session: &str) -> std::io::Result<()> {
    let content = if session.is_empty() {
        REFLOW_STOP_LEGACY
    } else {
        session
    };
    fs::write(control_dir.join("qt-reflow.stop"), content)
}

/// 로그오프 콜백에서 현재 세션의 복원만 즉시 요청한다. 응답 대기는 워치 루프가 맡는다.
pub fn request_helper_restore(appdata: &Path) -> std::io::Result<()> {
    if let Some(session) = detect_unclean_shutdown(appdata).filter(|id| !id.is_empty()) {
        write_stop_for_session(&control_dir_for(appdata), &session)?;
    }
    Ok(())
}

/// 잔재 헬퍼에게 복원 후 분리를 요청한다. 이전 프로세스가 죽어 자식만
/// 고아가 됐을 수 있으므로, 최대 `wait`까지 [`CLEAN_FINAL_STATES`]를
/// 기다린다. 응답이 없어도 호출자는 새로 시작한다.
///
/// 잔재 상태의 세션 id를 그대로 깨워 공유 제어 디렉터리의 다른 세션
/// 헬퍼를 건드리지 않는다.
pub fn nudge_stale_helper_to_restore(appdata: &Path, wait: Duration) {
    let control_dir = control_dir_for(appdata);
    let Some((session, _)) = unclean_shutdown_info(appdata).filter(|(id, _)| !id.is_empty()) else {
        return;
    };
    if write_stop_for_session(&control_dir, &session).is_err() {
        return;
    }
    let deadline = Instant::now() + wait;
    loop {
        match read_state_status(&control_dir) {
            Some((id, status))
                if id == session && CLEAN_FINAL_STATES.contains(&status.as_str()) =>
            {
                break;
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = fs::remove_file(control_dir.join("qt-reflow.stop"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn appdata_with_state(status: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-reflow-{}-{}",
            std::process::id(),
            STATUS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        fs::create_dir_all(control_dir_for(&dir)).unwrap();
        fs::write(
            control_dir_for(&dir).join("qt-reflow-state.json"),
            serde_json::json!({"session_id": "s-1", "status": status}).to_string(),
        )
        .unwrap();
        dir
    }

    static STATUS_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    #[test]
    fn unclean_shutdown_detected_only_for_applied_experiment() {
        for state in [
            "APPLIED_EXPERIMENT",
            "APPLY_PENDING",
            "RESTORE_FAILED",
            "REIDENTIFY_REQUIRED",
        ] {
            let dir = appdata_with_state(state);
            assert_eq!(detect_unclean_shutdown(&dir), Some("s-1".to_string()));
            let _ = std::fs::remove_dir_all(&dir);
        }

        for status in CLEAN_FINAL_STATES {
            let dir = appdata_with_state(status);
            assert_eq!(detect_unclean_shutdown(&dir), None);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn unknown_future_status_is_unclean() {
        // 미래 버전이 새 상태를 쓰면 잔재로 취급한다 (fail-safe).
        for status in ["MIGRATING", "APPLIED_EXPERIMENT_V2", ""] {
            let dir = appdata_with_state(status);
            assert_eq!(
                unclean_shutdown_info(&dir),
                Some(("s-1".to_string(), status.to_string()))
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
        for status in CLEAN_FINAL_STATES {
            let dir = appdata_with_state(status);
            assert_eq!(unclean_shutdown_info(&dir), None);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn missing_state_is_clean_and_corrupt_state_is_uncertain() {
        let dir =
            std::env::temp_dir().join(format!("qt6adb-reflow-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(detect_unclean_shutdown(&dir), None);

        fs::create_dir_all(control_dir_for(&dir)).unwrap();
        fs::write(
            control_dir_for(&dir).join("qt-reflow-state.json"),
            b"{not json",
        )
        .unwrap();
        assert_eq!(
            unclean_shutdown_info(&dir),
            Some((String::new(), "STATE_UNREADABLE".into()))
        );
        nudge_stale_helper_to_restore(&dir, Duration::ZERO);
        assert!(!control_dir_for(&dir).join("qt-reflow.stop").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stop_file_carries_target_session() {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-reflow-stopscope-{}-{}",
            std::process::id(),
            STATUS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let control = control_dir_for(&dir);
        fs::create_dir_all(&control).unwrap();
        // 자신의 세션을 쓰면 내용이 세션 id 그대로다 (다른 세션 헬퍼는 무시).
        write_stop_for_session(&control, "s-1").unwrap();
        assert_eq!(
            fs::read_to_string(control.join("qt-reflow.stop")).unwrap(),
            "s-1"
        );
        // 세션을 모르면 레거시 브로드캐스트로 폴백한다.
        write_stop_for_session(&control, "").unwrap();
        assert_eq!(
            fs::read_to_string(control.join("qt-reflow.stop")).unwrap(),
            REFLOW_STOP_LEGACY
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shutdown_signal_requests_only_the_known_dirty_session() {
        let dir = appdata_with_state("RESTORED");
        request_helper_restore(&dir).unwrap();
        assert!(!control_dir_for(&dir).join("qt-reflow.stop").exists());
        std::fs::remove_dir_all(dir).unwrap();

        let dir = appdata_with_state("APPLIED_EXPERIMENT");
        request_helper_restore(&dir).unwrap();
        let stop = std::fs::read_to_string(control_dir_for(&dir).join("qt-reflow.stop")).unwrap();
        assert_eq!(stop, "s-1");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stop_request_tracks_request_file() {
        let dir = std::env::temp_dir().join(format!("qt6adb-reflow-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(!stop_requested(&dir));
        fs::write(dir.join("watch-stop.request"), b"stop-and-restore").unwrap();
        assert!(stop_requested(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn appdata_with_target(status: &str, target_pid: u32) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-reflow-target-{}-{}",
            std::process::id(),
            STATUS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        fs::create_dir_all(control_dir_for(&dir)).unwrap();
        fs::write(
            control_dir_for(&dir).join("qt-reflow-state.json"),
            serde_json::json!({"session_id": "s-1", "status": status, "target_pid": target_pid})
                .to_string(),
        )
        .unwrap();
        dir
    }

    fn appdata_with_generation(status: &str, pid: u32, start: Option<u64>) -> PathBuf {
        let dir = appdata_with_target(status, pid);
        let mut state =
            serde_json::json!({"session_id": "s-1", "status": status, "target_pid": pid});
        if let Some(start) = start {
            state["target_start"] = start.into();
        }
        fs::write(
            control_dir_for(&dir).join("qt-reflow-state.json"),
            state.to_string(),
        )
        .unwrap();
        dir
    }

    #[test]
    fn settled_failure_is_retryable_only_for_the_same_generation() {
        const PID: u32 = 20348;
        const START: u64 = 134_420_251_076_939_582;
        for status in SETTLED_FAILURE_STATES {
            let dir = appdata_with_generation(status, PID, Some(START));
            assert!(settled_failure_for_generation(&dir, PID, START), "{status}");
            // 다른 PID·다른 세대·시작 시각 불명은 재시도하지 않는다.
            assert!(!settled_failure_for_generation(&dir, PID + 1, START));
            assert!(!settled_failure_for_generation(&dir, PID, START + 1));
            assert!(!settled_failure_for_generation(&dir, PID, 0));
            let _ = std::fs::remove_dir_all(&dir);
        }
        let dir = appdata_with_generation("RESTORE_FAILED", PID, None);
        assert!(!settled_failure_for_generation(&dir, PID, START));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn interrupted_hold_or_apply_is_not_a_settled_failure() {
        // 홀딩·적용 도중 끊긴 흔적과 정상 종료·미래 상태는 대상이 아니다.
        for status in [
            "APPLIED_EXPERIMENT",
            "APPLY_PENDING",
            "MIGRATING",
            "RESTORED",
        ] {
            let dir = appdata_with_generation(status, 7, Some(9));
            assert!(!settled_failure_for_generation(&dir, 7, 9), "{status}");
            let _ = std::fs::remove_dir_all(&dir);
        }
        let missing =
            std::env::temp_dir().join(format!("qt6adb-settled-none-{}", std::process::id()));
        assert!(!settled_failure_for_generation(&missing, 7, 9));
    }

    #[test]
    fn stale_target_pid_is_none_without_field_or_file() {
        // target_pid 없는 구 상태·깨진 파일·없는 파일은 PID 불명으로 취급한다.
        let dir = appdata_with_state("APPLIED_EXPERIMENT");
        assert_eq!(stale_target_pid(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);

        let missing =
            std::env::temp_dir().join(format!("qt6adb-reflow-notarget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&missing);
        assert_eq!(stale_target_pid(&missing), None);
    }

    #[test]
    fn prune_requires_evidence_the_recorded_target_is_gone() {
        // PID가 바뀌었으면(카카오톡 재시작) 잔재 파일을 정리한다.
        let dir = appdata_with_target("APPLIED_EXPERIMENT", 1111);
        assert!(prune_superseded_stale_state(
            &dir,
            Some(&[2222].into_iter().collect())
        ));
        assert!(!control_dir_for(&dir).join("qt-reflow-state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);

        // PID가 같으면 절대 지우지 않는다 (같은 세션의 잔재).
        let dir = appdata_with_target("APPLIED_EXPERIMENT", 1111);
        assert!(!prune_superseded_stale_state(
            &dir,
            Some(&[1111].into_iter().collect())
        ));
        assert!(control_dir_for(&dir).join("qt-reflow-state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);

        // Enumeration failure does not prove the target is gone.
        let dir = appdata_with_target("APPLIED_EXPERIMENT", 1111);
        assert!(!prune_superseded_stale_state(&dir, None));
        assert!(control_dir_for(&dir).join("qt-reflow-state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);

        // target_pid를 모르면(PID 불명) 지우지 않는다.
        let dir = appdata_with_state("APPLIED_EXPERIMENT");
        assert!(!prune_superseded_stale_state(
            &dir,
            Some(&[2222].into_iter().collect())
        ));
        assert!(control_dir_for(&dir).join("qt-reflow-state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_reflow_remains_unconfirmed_without_a_child_and_until_its_generation_is_gone() {
        let dir = appdata_with_target("APPLY_PENDING", 1111);
        let state_path = control_dir_for(&dir).join("qt-reflow-state.json");
        fs::write(&state_path, br#"{"session_id":"s-1","status":"APPLY_PENDING","target_pid":1111,"target_start":100}"#).unwrap();
        let live = [1111, 2222].into_iter().collect();
        assert!(confirm_restore(&dir, Ok(())).is_err());
        assert!(!prune_stale_with(&dir, Some(&live), |_| None));
        assert!(!prune_stale_with(&dir, Some(&live), |_| Some(100)));
        assert!(prune_stale_with(&dir, Some(&live), |_| Some(101)));
        assert!(confirm_restore(&dir, Ok(())).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn loader_replacement_counts_as_clean_end() {
        // 우리 Loader가 사라진 종료는 복원 실패도, 비정상 종료 잔재도 아니다.
        assert!(CLEAN_FINAL_STATES.contains(&STATE_LOADER_REPLACED));
        let dir = appdata_with_state(STATE_LOADER_REPLACED);
        nudge_stale_helper_to_restore(&dir, Duration::from_secs(2));
        assert!(!control_dir_for(&dir).join("qt-reflow.stop").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nudge_waits_for_restore_then_cleans_stop_file() {
        let dir = appdata_with_state("RESTORED");
        nudge_stale_helper_to_restore(&dir, Duration::from_secs(2));
        // 응답이 있으면 즉시 끝나고 요청 파일이 남지 않는다.
        assert!(!control_dir_for(&dir).join("qt-reflow.stop").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
