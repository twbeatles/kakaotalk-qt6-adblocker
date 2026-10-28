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

pub fn bundled_helper_available() -> bool {
    !HELPER_BYTES.is_empty()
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
        if self.target == Some((pid, start)) {
            if let Some(child) = &mut self.child {
                return match child.try_wait().map_err(|e| e.to_string())? {
                    None if self.state_is("APPLIED_EXPERIMENT") => Ok(()),
                    None => Err("레이아웃 실행기 상태 변경: 재식별 필요".to_string()),
                    Some(code) => Err(format!("레이아웃 실행기가 종료됨: {code}")),
                };
            }
        }
        self.stop()?;
        if HELPER_BYTES.is_empty() {
            return Err(
                "내장 레이아웃 실행기가 없습니다. build_reflow_helper.ps1 후 다시 빌드하세요"
                    .to_string(),
            );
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
        loop {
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
