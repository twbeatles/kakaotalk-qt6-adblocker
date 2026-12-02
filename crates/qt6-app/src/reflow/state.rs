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
    let (session, status) = read_state_status(&control_dir_for(appdata))?;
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
    let text = fs::read(control_dir_for(appdata).join("qt-reflow-state.json")).ok()?;
    let state: serde_json::Value = serde_json::from_slice(&text).ok()?;
    state
        .get("target_pid")?
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
}

/// 카카오톡 PID가 바뀌었으면 잔재 상태 파일을 정리한다.
///
/// 차단 꺼짐·관찰 전용 세션이 이어지면 같은 안내가 매 시작마다 반복되므로,
/// 살아 있는 타깃(`live_pid`)이 잔재의 `target_pid`와 다를 때만 파일을
/// 지운다. PID가 일치하거나 알 수 없으면(`live_pid == 0`, 필드 없음) 절대
/// 지우지 않는다. 삭제했으면 `true`.
pub fn prune_superseded_stale_state(appdata: &Path, live_pid: u32) -> bool {
    if live_pid == 0 {
        return false;
    }
    match stale_target_pid(appdata) {
        Some(stale) if stale != live_pid => {}
        _ => return false,
    }
    fs::remove_file(control_dir_for(appdata).join("qt-reflow-state.json")).is_ok()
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
    if let Some(session) = detect_unclean_shutdown(appdata) {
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
    let session = unclean_shutdown_info(appdata)
        .map(|(session, _)| session)
        .unwrap_or_default();
    if write_stop_for_session(&control_dir, &session).is_err() {
        return;
    }
    let deadline = Instant::now() + wait;
    loop {
        match read_state_status(&control_dir) {
            Some((_, status)) if CLEAN_FINAL_STATES.contains(&status.as_str()) => break,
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
    fn missing_or_corrupt_state_is_not_unclean() {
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
        assert_eq!(detect_unclean_shutdown(&dir), None);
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
    fn prune_deletes_only_when_live_pid_differs() {
        // PID가 바뀌었으면(카카오톡 재시작) 잔재 파일을 정리한다.
        let dir = appdata_with_target("APPLIED_EXPERIMENT", 1111);
        assert!(prune_superseded_stale_state(&dir, 2222));
        assert!(!control_dir_for(&dir).join("qt-reflow-state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);

        // PID가 같으면 절대 지우지 않는다 (같은 세션의 잔재).
        let dir = appdata_with_target("APPLIED_EXPERIMENT", 1111);
        assert!(!prune_superseded_stale_state(&dir, 1111));
        assert!(control_dir_for(&dir).join("qt-reflow-state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);

        // live 타깃이 없으면(pid 0) 지우지 않는다.
        let dir = appdata_with_target("APPLIED_EXPERIMENT", 1111);
        assert!(!prune_superseded_stale_state(&dir, 0));
        assert!(control_dir_for(&dir).join("qt-reflow-state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);

        // target_pid를 모르면(PID 불명) 지우지 않는다.
        let dir = appdata_with_state("APPLIED_EXPERIMENT");
        assert!(!prune_superseded_stale_state(&dir, 2222));
        assert!(control_dir_for(&dir).join("qt-reflow-state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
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
