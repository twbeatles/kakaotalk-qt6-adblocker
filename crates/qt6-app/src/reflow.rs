//! Bundled, hash-pinned Qt layout runtime. No Python installation is required.
//! The child restores its Qt change when stopped or when this process exits.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

include!(concat!(env!("OUT_DIR"), "/reflow_payload.rs"));

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 내장 실행기 부재 시 사용자에게 보여줄 복구 안내.
/// 스크립트명은 실제 파일(`scripts/build_native_reflow.ps1`)과 일치해야 한다.
pub(crate) fn missing_helper_message() -> String {
    "내장 레이아웃 실행기가 없습니다. scripts/build_native_reflow.ps1 후 다시 빌드하세요"
        .to_string()
}

pub fn bundled_helper_available() -> bool {
    !HELPER_BYTES.is_empty()
}

fn control_dir_for(appdata: &Path) -> PathBuf {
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
/// 죽은 것이다(정상 종료는 반드시 `RESTORED`·`TARGET_DETACHED`를 남긴다).
/// 단일 인스턴스 가드가 살아있는 동시 실행을 막으므로, 이 흔적은 잔재다.
/// 반환값: 잔재 세션 id.
pub fn detect_unclean_shutdown(appdata: &Path) -> Option<String> {
    let (session, status) = read_state_status(&control_dir_for(appdata))?;
    if status == "APPLIED_EXPERIMENT" {
        Some(session)
    } else {
        None
    }
}

/// 상주 중지 요청 파일이 있는지. 초기화 대기 중에도 매 틱 확인해
/// `--stop` 반응성을 유지한다 (30초 대기에 갇히지 않는다).
pub fn stop_requested(appdata: &Path) -> bool {
    appdata.join("watch-stop.request").is_file()
}

/// 잔재 헬퍼에게 복원 후 분리를 요청한다. 이전 프로세스가 죽어 자식만
/// 고아가 됐을 수 있으므로, 최대 `wait`까지 `RESTORED`·`TARGET_DETACHED`를
/// 기다린다. 응답이 없어도 호출자는 새로 시작한다.
pub fn nudge_stale_helper_to_restore(appdata: &Path, wait: Duration) {
    let control_dir = control_dir_for(appdata);
    if fs::write(control_dir.join("qt-reflow.stop"), b"restore-and-detach").is_err() {
        return;
    }
    let deadline = Instant::now() + wait;
    loop {
        match read_state_status(&control_dir) {
            Some((_, status)) if status == "RESTORED" || status == "TARGET_DETACHED" => break,
            _ => {}
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = fs::remove_file(control_dir.join("qt-reflow.stop"));
}

#[derive(Default)]
pub struct ReflowRuntime {
    child: Option<Child>,
    target: Option<(u32, u64)>,
    control_dir: PathBuf,
    session_id: String,
}

impl ReflowRuntime {
    pub fn ensure_running(&mut self, pid: u32, start: u64, appdata: &Path) -> Result<(), String> {
        if self.target == Some((pid, start))
            && let Some(child) = &mut self.child
        {
            return match child.try_wait().map_err(|e| e.to_string())? {
                None if self.state_is("APPLIED_EXPERIMENT") => Ok(()),
                None => Err("레이아웃 실행기 상태 변경: 재식별 필요".to_string()),
                Some(code) => Err(format!("레이아웃 실행기가 종료됨: {code}")),
            };
        }
        self.stop()?;
        if HELPER_BYTES.is_empty() {
            return Err(missing_helper_message());
        }
        self.control_dir = appdata.join("reflow-runtime");
        fs::create_dir_all(&self.control_dir).map_err(|e| e.to_string())?;
        let digest = hex::encode(Sha256::digest(HELPER_BYTES));
        let helper = self
            .control_dir
            .join(format!("qt6-reflow-{}.exe", &digest[..16]));
        let valid = fs::read(&helper)
            .map(|bytes| hex::encode(Sha256::digest(bytes)) == digest)
            .unwrap_or(false);
        if !valid {
            let temporary = self
                .control_dir
                .join(format!("helper-{}.tmp", std::process::id()));
            fs::write(&temporary, HELPER_BYTES).map_err(|e| e.to_string())?;
            fs::rename(&temporary, &helper).map_err(|e| e.to_string())?;
        }
        self.session_id = format!(
            "{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let log = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(self.control_dir.join("runtime.log"))
            .map_err(|e| e.to_string())?;
        let stderr = log.try_clone().map_err(|e| e.to_string())?;
        let child = Command::new(helper)
            .arg("--apply")
            .arg("--hold")
            .arg("--pid")
            .arg(pid.to_string())
            .arg("--control-dir")
            .arg(&self.control_dir)
            .arg("--session-id")
            .arg(&self.session_id)
            .arg("--parent-pid")
            .arg(std::process::id().to_string())
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(stderr)
            .spawn()
            .map_err(|e| e.to_string())?;
        self.child = Some(child);
        self.target = Some((pid, start));
        let deadline = Instant::now() + Duration::from_secs(30);
        let appdata = self.control_dir.parent().unwrap_or(Path::new("."));
        loop {
            if stop_requested(appdata) {
                let _ = self.stop();
                return Err("중지 요청으로 레이아웃 초기화 중단".to_string());
            }
            if self.state_is("APPLIED_EXPERIMENT") {
                return Ok(());
            }
            if let Some(code) = self
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .map_err(|e| e.to_string())?
            {
                return Err(format!(
                    "레이아웃 검증 실패 ({code}). runtime.log를 확인하세요"
                ));
            }
            if Instant::now() >= deadline {
                let _ = self.stop();
                return Err("레이아웃 초기화 시간 초과".to_string());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn state_is(&self, status: &str) -> bool {
        fs::read(self.control_dir.join("qt-reflow-state.json"))
            .ok()
            .and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok())
            .is_some_and(|state| {
                state["session_id"] == self.session_id && state["status"] == status
            })
    }

    pub fn stop(&mut self) -> Result<(), String> {
        let Some(child) = &mut self.child else {
            return Ok(());
        };
        if child.try_wait().map_err(|e| e.to_string())?.is_none() {
            fs::write(
                self.control_dir.join("qt-reflow.stop"),
                b"restore-and-detach",
            )
            .map_err(|e| e.to_string())?;
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err("레이아웃 복원 응답 대기 시간 초과".to_string());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        self.child = None;
        self.target = None;
        if !self.state_is("RESTORED") && !self.state_is("TARGET_DETACHED") {
            return Err("레이아웃 실행기의 복원 완료가 확인되지 않았습니다".to_string());
        }
        Ok(())
    }
}

impl Drop for ReflowRuntime {
    fn drop(&mut self) {
        let _ = self.stop();
    }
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
        let dir = appdata_with_state("APPLIED_EXPERIMENT");
        assert_eq!(detect_unclean_shutdown(&dir), Some("s-1".to_string()));
        let _ = std::fs::remove_dir_all(&dir);

        for status in ["RESTORED", "TARGET_DETACHED"] {
            let dir = appdata_with_state(status);
            assert_eq!(detect_unclean_shutdown(&dir), None);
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
    fn missing_helper_message_names_real_build_script() {
        assert!(
            missing_helper_message().contains("build_native_reflow.ps1"),
            "안내 메시지는 실제 스크립트명을 가리켜야 한다"
        );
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

    #[test]
    fn nudge_waits_for_restore_then_cleans_stop_file() {
        let dir = appdata_with_state("RESTORED");
        nudge_stale_helper_to_restore(&dir, Duration::from_secs(2));
        // 응답이 있으면 즉시 끝나고 요청 파일이 남지 않는다.
        assert!(!control_dir_for(&dir).join("qt-reflow.stop").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
