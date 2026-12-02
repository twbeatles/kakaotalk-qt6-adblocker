//! 레이아웃 헬퍼 프로세스 생명주기.
//!
//! SRP: `ReflowRuntime`의 기동·대기·복원·정리만 담당한다. 프로토콜 대조는
//! `super::protocol`, 상태 판정은 `super::state`, 종료 진단은
//! `super::diagnosis`에 위임한다 (DIP).

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use super::diagnosis::describe_helper_exit;
use super::protocol::{
    CREATE_NO_WINDOW, HELPER_BYTES, missing_helper_message, verify_helper_protocol,
};
use super::state::{CLEAN_FINAL_STATES, STATE_LOADER_REPLACED, stop_requested};

/// 헬퍼에 넘기는 타깃 이미지 핀 (소문자/대문자 64 hex).
///
/// 호스트가 서명자 검증(`verify_current_build`)을 통과한 직후 계산한다.
/// 헬퍼는 주입 직전에 같은 파일을 다시 해시해 대조하므로, 검증과 주입
/// 사이에 바이너리가 바뀌면 변경 없이 거부된다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagePins {
    pub exe: String,
    /// Qt6Core, Qt6Gui, Qt6Qml, Qt6Quick 순서.
    pub qt: [String; 4],
}

impl ImagePins {
    /// 헬퍼 명령줄 인자 (`--pin-exe X --pin-qt a,b,c,d`).
    pub fn helper_args(&self) -> [String; 4] {
        [
            "--pin-exe".to_string(),
            self.exe.clone(),
            "--pin-qt".to_string(),
            self.qt.join(","),
        ]
    }
}

/// 레이아웃 헬퍼 복원 응답 대기 (정상 종료 경로).
pub const RESTORE_WAIT: Duration = Duration::from_secs(15);
/// 강제 종료(콘솔 닫기·로그오프·OS 종료) 경로의 복원 응답 대기.
/// 콘솔 제어 핸들러의 유예(`CLOSE_EVENT_GRACE` 4.5초) 안에 끝나야 하므로
/// 정상 경로보다 짧다. 초과분은 다음 시작의 비정상 종료 감지가 흡수한다.
pub const FORCED_CLOSE_WAIT: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct ReflowRuntime {
    child: Option<Child>,
    target: Option<(u32, u64)>,
    control_dir: PathBuf,
    session_id: String,
}

impl ReflowRuntime {
    /// 헬퍼가 정리를 유지 중인지 확인하고, 아니면 새로 기동해 적용을 기다린다.
    ///
    /// `pins`는 헬퍼를 새로 띄울 때만 호출된다 (유지 중이면 해시 계산 없음).
    /// `idle`은 대기 중 100ms마다 호출된다 (트레이 펌프 등). `true`를
    /// 돌려주면 중지 요청으로 보고 초기화를 중단한다.
    pub fn ensure_running(
        &mut self,
        pid: u32,
        start: u64,
        pins: impl FnOnce() -> Result<ImagePins, String>,
        appdata: &Path,
        mut idle: impl FnMut() -> bool,
    ) -> Result<(), String> {
        if self.target == Some((pid, start))
            && let Some(child) = &mut self.child
        {
            match child.try_wait().map_err(|e| e.to_string())? {
                None if self.state_is("APPLIED_EXPERIMENT") => return Ok(()),
                None => return Err("레이아웃 실행기 상태 변경: 재식별 필요".to_string()),
                // 카카오톡이 Loader를 다시 만들었다: 실패로 세지 않고 아래에서
                // 새 Loader에 바로 다시 적용한다.
                Some(_) if self.state_is(STATE_LOADER_REPLACED) => {
                    self.child = None;
                    self.target = None;
                }
                Some(code) => return Err(describe_helper_exit(&self.control_dir, code)),
            }
        }
        self.stop()?;
        if HELPER_BYTES.is_empty() {
            return Err(missing_helper_message());
        }
        let pins = pins()?;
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
        verify_helper_protocol(&helper)?;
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
            .args(pins.helper_args())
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
            if stop_requested(appdata) || idle() {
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
                return Err(describe_helper_exit(&self.control_dir, code));
            }
            if Instant::now() >= deadline {
                let _ = self.stop();
                return Err("레이아웃 초기화 시간 초과".to_string());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// 레이아웃 실행기를 붙잡고 있는가 (트레이 표시용; 생존 확인은 하지 않는다).
    pub fn is_holding(&self) -> bool {
        self.child.is_some()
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
        self.stop_with(|| {})
    }

    /// `stop`과 같되, 복원 응답을 기다리는 동안 100ms마다 `idle`을 호출한다.
    pub fn stop_with(&mut self, idle: impl FnMut()) -> Result<(), String> {
        self.stop_with_deadline(RESTORE_WAIT, idle)
    }

    /// `stop_with`과 같되, 복원 응답 대기 제한을 호출자가 정한다.
    /// 강제 종료 경로에서는 OS 유예 안에 끝나야 하므로 짧은 deadline을 쓴다.
    pub fn stop_with_deadline(
        &mut self,
        deadline: Duration,
        idle: impl FnMut(),
    ) -> Result<(), String> {
        self.stop_with_budget(deadline, idle, || deadline)
    }

    pub fn stop_with_budget(
        &mut self,
        budget: Duration,
        mut idle: impl FnMut(),
        remaining: impl Fn() -> Duration,
    ) -> Result<(), String> {
        let Some(child) = &mut self.child else {
            return Ok(());
        };
        if child.try_wait().map_err(|e| e.to_string())?.is_none() {
            // 자신의 세션만 깨운다: 제어 디렉터리를 공유하는 다른 세션 헬퍼는
            // 이 파일을 무시한다 (레거시 내용은 브로드캐스트).
            super::state::write_stop_for_session(&self.control_dir, &self.session_id)
                .map_err(|e| e.to_string())?;
            let deadline = Instant::now() + budget;
            loop {
                if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                    break;
                }
                let wait = deadline
                    .saturating_duration_since(Instant::now())
                    .min(remaining());
                if wait.is_zero() {
                    // 응답 없는 헬퍼는 kill하고 핸들을 정리한다: 좀비로 두면
                    // 다음 ensure_running 판단을 오염시킨다. 복원 없이 끝난
                    // 흔적은 다음 시작의 비정상 종료 감지가 흡수한다.
                    let _ = child.kill();
                    self.child = None;
                    self.target = None;
                    return Err("레이아웃 복원 응답 대기 시간 초과".to_string());
                }
                idle();
                std::thread::sleep(Duration::from_millis(100).min(wait));
            }
        }
        self.child = None;
        self.target = None;
        if !CLEAN_FINAL_STATES
            .iter()
            .any(|status| self.state_is(status))
        {
            return Err("레이아웃 실행기의 복원 완료가 확인되지 않았습니다".to_string());
        }
        Ok(())
    }
}

impl Drop for ReflowRuntime {
    fn drop(&mut self) {
        // 종료 경로(teardown)는 `stop_with`을 명시 호출하므로, Drop은 패닉 등
        // 비정상 경로의 안전망이다. 여기서 대기하면 종료가 최대 15초 멈추므로
        // 중지 요청 후 kill하고 기다리지 않는다. 복원 없이 끝난 흔적은 다음
        // 시작의 비정상 종료 감지가 흡수한다.
        if let Some(child) = &mut self.child {
            let _ = super::state::write_stop_for_session(&self.control_dir, &self.session_id);
            let _ = child.kill();
        }
        self.child = None;
        self.target = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_runtime_matches_the_current_build_artifact() {
        let helper = std::env::var_os("QT6_REFLOW_HELPER_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/reflow-helper/qt6-reflow.exe")
            });
        if let Ok(bytes) = fs::read(helper) {
            assert_eq!(
                Sha256::digest(HELPER_BYTES),
                Sha256::digest(&bytes),
                "rebuild Rust after rebuilding the native helper"
            );
        } else {
            assert!(
                HELPER_BYTES.is_empty(),
                "embedded helper lacks its build artifact"
            );
        }
    }

    #[test]
    fn idle_runtime_stop_is_noop_ok() {
        // 기동한 헬퍼가 없으면 복원 대기 없이 즉시 성공한다.
        let mut runtime = ReflowRuntime::default();
        assert!(runtime.stop().is_ok());
        assert!(runtime.stop_with(|| {}).is_ok());
    }
}
