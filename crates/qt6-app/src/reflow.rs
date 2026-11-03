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

/// 내장 레이아웃 실행기 프로토콜 버전. `native/reflow/reflow_proto.h`의
/// `REFLOW_PROTOCOL`과 동기화한다 (한쪽을 바꾸면 다른 쪽도 바꾼다).
pub const REFLOW_PROTOCOL: &str = "qt6-reflow/2";

/// 헬퍼가 복원할 것 없이 끝났음을 뜻하는 상태 (`reflow_proto.h`와 동기화).
/// 카카오톡이 Loader를 다시 만들어 우리 소유분이 사라졌다: 실패가 아니며
/// 즉시 새 Loader에 다시 적용한다.
pub const STATE_LOADER_REPLACED: &str = "LOADER_REPLACED";

/// 정상 종료로 보는 헬퍼 최종 상태. 이 외의 종료는 복원 미확인이다.
pub const CLEAN_FINAL_STATES: [&str; 3] = ["RESTORED", "TARGET_DETACHED", STATE_LOADER_REPLACED];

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

/// `runtime.log` 끝에서 진단 단서를 뽑는다 (최대 `max_chars`).
///
/// 헬퍼의 stdout(JSON 관측치, 수십 KB 가능)과 stderr(진단 한 줄)가 같은
/// 파일에 섞이므로 빈 줄·거대 JSON 한 줄은 건너뛰고 마지막 짧은 진단 줄을
/// 고른다. 헬퍼는 채팅 제목 등 개인정보를 남기지 않는다.
fn runtime_log_tail(control_dir: &Path, max_chars: usize) -> Option<String> {
    let bytes = fs::read(control_dir.join("runtime.log")).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut picked: Option<&str> = None;
    for line in text.lines().rev() {
        let line = line.trim();
        if line.is_empty() || line.len() > 300 {
            continue;
        }
        picked = Some(line);
        break;
    }
    let tail = picked?;
    if tail.chars().count() <= max_chars {
        return Some(tail.to_string());
    }
    Some(tail.chars().take(max_chars).collect())
}

/// 헬퍼 종료 보고: exit 코드 + `runtime.log` 단서 + 로그 폴더 안내.
/// 풍선(`szInfo` 256 wchar)에서 잘리더라도 앱 로그에는 전체가 남는다.
fn describe_helper_exit(control_dir: &Path, code: impl std::fmt::Display) -> String {
    const HINT: &str = "트레이 [로그 폴더 열기]의 reflow-runtime/runtime.log 확인";
    match runtime_log_tail(control_dir, 150) {
        Some(tail) => format!("레이아웃 검증 실패 ({code}): {tail} · {HINT}"),
        None => format!("레이아웃 검증 실패 ({code}) · {HINT}"),
    }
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
    let (session, status) = read_state_status(&control_dir_for(appdata))?;
    if matches!(
        status.as_str(),
        "APPLIED_EXPERIMENT" | "RESTORE_FAILED" | "REIDENTIFY_REQUIRED"
    ) {
        Some(session)
    } else {
        None
    }
}

/// 상주 중지 요청 파일이 있는지. 초기화 대기 중에도 매 틱 확인해
/// `--stop` 반응성을 유지한다 (30초 대기에 갇히지 않는다).
pub fn stop_requested(appdata: &Path) -> bool {
    appdata.join(crate::config::WATCH_STOP_FILE).is_file()
}

/// 잔재 헬퍼에게 복원 후 분리를 요청한다. 이전 프로세스가 죽어 자식만
/// 고아가 됐을 수 있으므로, 최대 `wait`까지 [`CLEAN_FINAL_STATES`]를
/// 기다린다. 응답이 없어도 호출자는 새로 시작한다.
pub fn nudge_stale_helper_to_restore(appdata: &Path, wait: Duration) {
    let control_dir = control_dir_for(appdata);
    if fs::write(control_dir.join("qt-reflow.stop"), b"restore-and-detach").is_err() {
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

/// 레이아웃 정리 재시도 간격. 실패할 때마다 다음 칸으로 넘어가고,
/// 칸을 다 쓰면 사용자의 명시적 재적용(또는 타깃 재시작)까지 멈춘다.
pub const RETRY_DELAYS: [Duration; 5] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
    Duration::from_secs(900),
];

/// 이만큼 적용이 유지되면 실패 횟수를 초기화한다. 짧은 성공·실패 반복이
/// 무한 재시도가 되지 않게 "안정"의 기준을 둔다.
pub const RETRY_STABLE_RESET: Duration = Duration::from_secs(120);

/// 레이아웃 정리 재시도 정책 (순수 상태, 시각 주입으로 테스트한다).
///
/// 헬퍼 종료·초기화 실패는 GUI 지연처럼 일시적일 수 있으므로 즉시 영구
/// 중단하지 않고 백오프로 다시 시도한다. 사용자 의도(`apply_mode`)는
/// 여기서 바꾸지 않는다.
#[derive(Debug, Default, Clone)]
pub struct ReflowRetry {
    failures: u32,
    next_at: Option<Instant>,
    applied_since: Option<Instant>,
}

impl ReflowRetry {
    /// 연속 실패가 재시도 칸을 모두 소진했는가.
    pub fn halted(&self) -> bool {
        self.failures as usize > RETRY_DELAYS.len()
    }

    /// 지금 시도해도 되는가 (백오프 대기 중이거나 중단이면 false).
    pub fn due(&self, now: Instant) -> bool {
        !self.halted() && self.next_at.is_none_or(|at| now >= at)
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    /// 적용 유지 확인. 안정 기준을 넘기면 실패 이력을 지운다.
    pub fn on_success(&mut self, now: Instant) {
        self.next_at = None;
        let since = *self.applied_since.get_or_insert(now);
        if now.duration_since(since) >= RETRY_STABLE_RESET {
            self.failures = 0;
        }
    }

    /// 실패 기록. 다음 재시도까지의 간격, 한도 도달이면 `None`.
    pub fn on_failure(&mut self, now: Instant) -> Option<Duration> {
        self.applied_since = None;
        self.failures = self.failures.saturating_add(1);
        match RETRY_DELAYS.get(self.failures as usize - 1) {
            Some(delay) => {
                self.next_at = Some(now + *delay);
                Some(*delay)
            }
            None => {
                self.next_at = None;
                None
            }
        }
    }

    /// 명시적 재적용·타깃 재시작: 이력 없이 새로 시작한다.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Default)]
pub struct ReflowRuntime {
    child: Option<Child>,
    target: Option<(u32, u64)>,
    control_dir: PathBuf,
    session_id: String,
}

/// 헬퍼 기동 전 프로토콜 대조. 불일치면 30초 초기화 대기를 타기 전에
/// 즉시 명확한 에러로 실패한다.
fn verify_helper_protocol(helper: &Path) -> Result<(), String> {
    use std::io::Read as _;
    let mut child = Command::new(helper)
        .arg("--protocol-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("레이아웃 실행기 기동 실패: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(_) => break,
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("레이아웃 실행기 프로토콜 확인 시간 초과".to_string());
            }
        }
    }
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    let _ = child.wait();
    if out.trim() == REFLOW_PROTOCOL {
        Ok(())
    } else {
        Err(format!(
            "레이아웃 실행기 프로토콜 불일치 (expected {REFLOW_PROTOCOL}): scripts/build_native_reflow.ps1로 내장 실행기를 다시 빌드하세요"
        ))
    }
}

impl ReflowRuntime {
    /// 헬퍼가 정리를 유지 중인지 확인하고, 아니면 새로 기동해 적용을 기다린다.
    ///
    /// `idle`은 대기 중 100ms마다 호출된다 (트레이 펌프 등). `true`를
    /// 돌려주면 중지 요청으로 보고 초기화를 중단한다.
    pub fn ensure_running(
        &mut self,
        pid: u32,
        start: u64,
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
    pub fn stop_with(&mut self, mut idle: impl FnMut()) -> Result<(), String> {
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
                    // 응답 없는 헬퍼는 kill하고 핸들을 정리한다: 좀비로 두면
                    // 다음 ensure_running 판단을 오염시킨다. 복원 없이 끝난
                    // 흔적은 다음 시작의 비정상 종료 감지가 흡수한다.
                    let _ = child.kill();
                    self.child = None;
                    self.target = None;
                    return Err("레이아웃 복원 응답 대기 시간 초과".to_string());
                }
                idle();
                std::thread::sleep(Duration::from_millis(100));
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
            let _ = fs::write(
                self.control_dir.join("qt-reflow.stop"),
                b"restore-and-detach",
            );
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
    fn idle_runtime_stop_is_noop_ok() {
        // 기동한 헬퍼가 없으면 복원 대기 없이 즉시 성공한다.
        let mut runtime = ReflowRuntime::default();
        assert!(runtime.stop().is_ok());
        assert!(runtime.stop_with(|| {}).is_ok());
    }

    fn control_with_runtime_log(body: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-reflow-logtail-{}-{}",
            std::process::id(),
            STATUS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        fs::create_dir_all(control_dir_for(&dir)).unwrap();
        fs::write(control_dir_for(&dir).join("runtime.log"), body).unwrap();
        dir
    }

    #[test]
    fn helper_exit_message_carries_tail_and_log_guidance() {
        // 거대 JSON 관측 줄은 건너뛰고 마지막 진단 한 줄을 골라낸다.
        let big = format!("{{\"nodes\": \"{}\"}}", "n".repeat(2000));
        let dir = control_with_runtime_log(&format!("{big}\nExpected one verified main window\n"));
        let message = describe_helper_exit(&control_dir_for(&dir), "exit code: 1");
        assert!(message.contains("exit code: 1"), "{message}");
        assert!(
            message.contains("Expected one verified main window"),
            "{message}"
        );
        assert!(message.contains("reflow-runtime/runtime.log"), "{message}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn helper_exit_message_without_log_still_guides_to_logs() {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-reflow-nolog-{}-{}",
            std::process::id(),
            STATUS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        fs::create_dir_all(control_dir_for(&dir)).unwrap();
        let message = describe_helper_exit(&control_dir_for(&dir), "exit code: 1");
        assert!(message.contains("exit code: 1"), "{message}");
        assert!(message.contains("reflow-runtime/runtime.log"), "{message}");
        let _ = std::fs::remove_dir_all(&dir);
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
    fn retry_backs_off_then_halts() {
        let t0 = Instant::now();
        let mut retry = ReflowRetry::default();
        assert!(retry.due(t0));
        for (index, delay) in RETRY_DELAYS.iter().enumerate() {
            assert_eq!(retry.on_failure(t0), Some(*delay), "failure #{}", index + 1);
            assert!(!retry.due(t0), "must wait out the backoff");
            assert!(retry.due(t0 + *delay));
        }
        assert_eq!(retry.on_failure(t0), None);
        assert!(retry.halted());
        assert!(!retry.due(t0 + Duration::from_secs(86_400)));
        retry.reset();
        assert!(retry.due(t0) && retry.failures() == 0);
    }

    #[test]
    fn retry_failures_reset_only_after_stable_apply() {
        let t0 = Instant::now();
        let mut retry = ReflowRetry::default();
        retry.on_failure(t0);
        retry.on_failure(t0);
        // 짧게 성공했다 다시 실패하면 이력이 이어진다 (무한 재시도 방지).
        retry.on_success(t0 + Duration::from_secs(20));
        retry.on_success(t0 + Duration::from_secs(30));
        assert_eq!(retry.failures(), 2);
        assert_eq!(
            retry.on_failure(t0 + Duration::from_secs(31)),
            Some(RETRY_DELAYS[2])
        );
        // 안정 기준 이상 유지되면 초기화된다.
        let later = t0 + Duration::from_secs(400);
        retry.on_success(later);
        retry.on_success(later + RETRY_STABLE_RESET);
        assert_eq!(retry.failures(), 0);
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
    fn protocol_matches_native_header() {
        let header = include_str!("../../../native/reflow/reflow_proto.h");
        assert!(
            header.contains(&format!("#define REFLOW_PROTOCOL \"{REFLOW_PROTOCOL}\"")),
            "reflow_proto.h와 프로토콜 문자열이 같아야 한다"
        );
        assert!(
            header.contains(&format!("#define ST_REPLACED \"{STATE_LOADER_REPLACED}\"")),
            "Loader 교체 상태 문자열이 같아야 한다"
        );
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
