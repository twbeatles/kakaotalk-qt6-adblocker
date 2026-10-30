//! 셀프 업데이트 헬퍼 (참조 저장소 `kakao-updater/src/lib.rs` 이식).
//!
//! 원본: `kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-updater/src/lib.rs` + `transaction.rs`,
//! 커밋 `87e697f`, MIT)
//! 변경점:
//! - 프로토콜 토큰: `qt6-adblocker-updater-protocol-1` (독립 채널).
//! - 준비파일 환경변수: `QT6ADB_UPDATE_READY_FILE` (독립 이름).
//! - 로깅: `tracing` 대신 표준 에러 출력 (의존성 최소화).
//! - 교체/백업/복구 트랜잭션 로직은 동일.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sha2::{Digest, Sha256};

mod transaction;
pub use transaction::{PreparedInstall, restore_previous_version};

pub const HELPER_PROTOCOL: &str = "qt6-adblocker-updater-protocol-1";
/// 헬퍼↔앱 준비 handshake 파일 경로를 전달하는 환경변수 (독립 이름).
pub const READY_FILE_ENV: &str = "QT6ADB_UPDATE_READY_FILE";

#[derive(Debug, thiserror::Error)]
pub enum HelperError {
    #[error("현재 실행 파일이 존재하지 않습니다: {0}")]
    CurrentMissing(PathBuf),
    #[error("새 업데이트 파일이 존재하지 않습니다: {0}")]
    ReplacementMissing(PathBuf),
    #[error("새 업데이트 파일 크기가 0입니다: {0}")]
    ReplacementEmpty(PathBuf),
    #[error("상위 프로세스({0}) 대기 시간 초과")]
    WaitTimeout(u32),
    #[error("백업 생성 실패: {0}")]
    BackupFailed(String),
    #[error("실행 파일 교체 실패: {0}")]
    ReplaceFailed(String),
    #[error("새 버전 실행 실패: {0}")]
    RelaunchFailed(String),
    #[error("롤백 실패: {0}")]
    RollbackFailed(String),
    #[error("새 업데이트 파일 해시가 일치하지 않습니다: {0}")]
    ReplacementHashMismatch(String),
}

/// 교체 옵션. `expected_sha256`은 다운로드 시 검증된 해시를 헬퍼가
/// 교체 직전에 재확인한다 (스테이징 대기 중 변조 방지).
#[derive(Debug, Clone, Default)]
pub struct UpdateOptions {
    pub relaunch: bool,
    pub relaunch_args: Vec<String>,
    pub expected_sha256: Option<String>,
    /// None이면 준비 handshake 없이 단순 실행한다.
    pub readiness_timeout: Option<Duration>,
}

impl HelperError {
    pub fn is_missing_backup(&self) -> bool {
        matches!(self, HelperError::RollbackFailed(msg) if msg.contains("usable backup missing"))
    }

    pub fn is_lock_related(&self) -> bool {
        if self.is_missing_backup() {
            return false;
        }
        matches!(
            self,
            HelperError::WaitTimeout(_)
                | HelperError::BackupFailed(_)
                | HelperError::ReplaceFailed(_)
                | HelperError::RollbackFailed(_)
        )
    }
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

pub fn wait_for_process_exit(pid: u32, timeout: Duration) -> Result<(), HelperError> {
    if pid == 0 {
        return Ok(());
    }

    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };

        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) };
        let Ok(handle) = handle else {
            // 이미 종료된 프로세스.
            return Ok(());
        };
        if handle.is_invalid() {
            return Ok(());
        }

        let timeout_ms = timeout.as_millis().min(u32::MAX as u128) as u32;
        let wait_res = unsafe { WaitForSingleObject(handle, timeout_ms) };
        let _ = unsafe { CloseHandle(handle) };

        if wait_res == WAIT_OBJECT_0 {
            Ok(())
        } else if wait_res == WAIT_TIMEOUT {
            Err(HelperError::WaitTimeout(pid))
        } else {
            // 기타 반환값은 종료된 것으로 간주.
            Ok(())
        }
    }

    #[cfg(not(windows))]
    {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            std::thread::sleep(Duration::from_millis(50));
            // 비-Windows 테스트 스텁.
            break;
        }
        Ok(())
    }
}

/// 실패한 업데이트 후 이전 버전을 다시 시작해야 하는지.
/// 대기 시간 초과는 앱이 아직 실행 중이므로 복사본을 띄우면 안 된다.
pub fn should_relaunch_previous(err: &HelperError) -> bool {
    !matches!(err, HelperError::WaitTimeout(_))
}

/// 재실행 직후 조기 종료를 감지하는 유예 시간.
/// spawn 성공 직후 죽는 바이너리를 "성공"으로 보고하지 않기 위함이다.
pub const RELAUNCH_EARLY_EXIT_GRACE: Duration = Duration::from_secs(2);

/// `current`(실패·롤백 후 이전 버전)를 시작한다.
/// 자식에게 handshake/부트로더 마커가 새지 않도록 환경을 살균한다.
///
/// spawn에 성공해도 유예 시간 안에 자식이 죽으면 `false`를 돌려준다.
/// 살아남은 자식은 그대로 두고 `true`를 돌려준다.
pub fn relaunch_previous(current: &Path, args: &[String]) -> bool {
    if !current.is_file() {
        return false;
    }
    let mut cmd = Command::new(current);
    cmd.args(args);
    sanitize_command_env(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            eprintln!("relaunch: failed to start previous version: {err}");
            return false;
        }
    };
    let deadline = std::time::Instant::now() + RELAUNCH_EARLY_EXIT_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                eprintln!("relaunch: previous version exited early: {status}");
                return false;
            }
            Ok(None) => {}
            Err(err) => {
                eprintln!("relaunch: failed to poll previous version: {err}");
                return false;
            }
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    eprintln!(
        "relaunch: relaunched previous version {}",
        current.display()
    );
    true
}

/// 설치된 실행 파일 옆의 표준 백업 (`app.exe` → `app.exe.old`).
/// 고정 이름 하나로 복구를 예측 가능하게 한다.
pub fn backup_path_for(current: &Path) -> PathBuf {
    current.with_extension("exe.old")
}

/// 자식 프로세스 환경에서 제거해야 하는 변수인지.
/// 백업 무결성 기록 (`app.exe.old` → `app.exe.old.sha256`).
///
/// 교체 성공 직후 백업의 sha256을 별도 파일에 기록한다. 롤백·복구는
/// 백업 해시를 이 기록과 대조해 변조·부분 손상을 걸러낸다. 기록이 없는
/// 구버전 설치는 종전대로 진행한다 (거부하지 않음).
pub fn backup_hash_path_for(current: &Path) -> PathBuf {
    let mut sidecar = backup_path_for(current).into_os_string();
    sidecar.push(".sha256");
    PathBuf::from(sidecar)
}

/// 교체 성공 직후 백업 해시를 기록한다. 실패해도 교체 자체는 유지하고
/// 경고만 남긴다 (기록은 차회 검증의 정확도를 높이는 부가물이다).
fn record_backup_hash(current: &Path) {
    let backup = backup_path_for(current);
    match sha256_file(&backup) {
        Ok(hash) => {
            if let Err(err) = std::fs::write(backup_hash_path_for(current), format!("{hash}\n")) {
                eprintln!("update: backup hash record failed: {err}");
            }
        }
        Err(err) => eprintln!("update: backup hash record failed: {err}"),
    }
}

/// 백업 해시를 사이드카 기록과 대조한다. 기록이 없으면(구버전 설치)
/// 종전대로 진행한다. `enforce`가 거짓이면(중단 복구 경로) 불일치해도
/// 설치본이 없는 상태를 남기지 않기 위해 경고만 하고 진행한다.
fn verify_backup_hash(current: &Path, enforce: bool) -> Result<(), HelperError> {
    let sidecar = backup_hash_path_for(current);
    let expected = match std::fs::read_to_string(&sidecar) {
        Ok(text) => text.trim().to_string(),
        Err(_) => return Ok(()),
    };
    let backup = backup_path_for(current);
    let actual = sha256_file(&backup).map_err(|err| {
        HelperError::RollbackFailed(format!(
            "backup hash check failed ({}): {err}",
            backup.display()
        ))
    })?;
    if actual.eq_ignore_ascii_case(&expected) {
        return Ok(());
    }
    let message = format!(
        "backup hash mismatch ({} may be tampered): expected {expected}, got {actual}",
        backup.display()
    );
    if enforce {
        Err(HelperError::RollbackFailed(message))
    } else {
        eprintln!("recover: {message} — proceeding to avoid a missing install");
        Ok(())
    }
}

pub fn should_strip_env_var(name: &str) -> bool {
    name == READY_FILE_ENV
        || name == "_MEIPASS"
        || name.starts_with("_PYI_")
        || name.starts_with("_MEI_")
}

/// 자식에게 직접 설정됐을 수 있는 알려진 키 (와일드카드 열거 불가분).
const KNOWN_STRIP_KEYS: &[&str] = &[
    READY_FILE_ENV,
    "_MEIPASS",
    "_MEIPASS2",
    "_PYI_APPLICATION_HOME_DIR",
    "_PYI_ARCHIVE_FILE",
    "_PYI_PARENT_PROCESS_LEVEL",
    "_MEI_TMPDIR",
];

/// handshake/부트로더 마커를 자식 명령 환경에서 제거한다.
pub fn sanitize_command_env(cmd: &mut Command) {
    let polluted: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| should_strip_env_var(k))
        .collect();
    for key in polluted {
        cmd.env_remove(&key);
    }
    for key in KNOWN_STRIP_KEYS {
        cmd.env_remove(key);
    }
}

/// 이전 실행이 두 rename 사이에서 중단된 상태 복구: `current`가 없고
/// 백업이 있으면 백업을 되돌린다. 다음 시도가 설치 상태에서 시작한다.
pub fn recover_interrupted_swap(current: &Path) -> Result<bool, HelperError> {
    let backup = backup_path_for(current);
    if current.exists() || !backup.exists() {
        return Ok(false);
    }
    // 중단 상태에서도 백업 변조는 경고한다. current가 없어 복구 자체를
    // 막을 수는 없으므로(벽돌 방지) 경고 후 진행한다.
    verify_backup_hash(current, false)?;
    std::fs::rename(&backup, current).map_err(|err| {
        HelperError::RollbackFailed(format!(
            "interrupted update recovery failed ({} -> {}): {err}",
            backup.display(),
            current.display()
        ))
    })?;
    eprintln!("recover: restored interrupted update {}", current.display());
    Ok(true)
}

/// 설치하지 않기로 한 스테이징 파일을 버린다.
pub fn discard_replacement(replacement: &Path) {
    if replacement.is_file() {
        let _ = std::fs::remove_file(replacement);
    }
}

pub fn update_executable(
    current: &Path,
    replacement: &Path,
    pid: u32,
    timeout: Duration,
    relaunch: bool,
) -> Result<(), HelperError> {
    update_executable_with(
        current,
        replacement,
        pid,
        timeout,
        &UpdateOptions {
            relaunch,
            ..UpdateOptions::default()
        },
    )
}

pub fn update_executable_with(
    current: &Path,
    replacement: &Path,
    pid: u32,
    timeout: Duration,
    options: &UpdateOptions,
) -> Result<(), HelperError> {
    let relaunch = options.relaunch;
    eprintln!(
        "update: {} -> {} (pid {pid})",
        replacement.display(),
        current.display()
    );

    // 1. 대상 프로세스 종료 대기.
    wait_for_process_exit(pid, timeout)?;

    // 1b. rename 사이 중단 복구.
    recover_interrupted_swap(current)?;

    // 2. 경로 검증.
    if !current.exists() {
        return Err(HelperError::CurrentMissing(current.to_path_buf()));
    }
    if !replacement.exists() {
        return Err(HelperError::ReplacementMissing(replacement.to_path_buf()));
    }
    let source = replacement.canonicalize().ok();
    if source.is_some()
        && (source == current.canonicalize().ok()
            || source == backup_path_for(current).canonicalize().ok())
    {
        return Err(HelperError::ReplaceFailed(
            "replacement must be a separate download".into(),
        ));
    }
    let meta = std::fs::metadata(replacement)
        .map_err(|_e| HelperError::ReplacementMissing(replacement.to_path_buf()))?;
    if meta.len() == 0 {
        return Err(HelperError::ReplacementEmpty(replacement.to_path_buf()));
    }
    if let Some(expected) = options.expected_sha256.as_deref() {
        let actual = sha256_file(replacement)
            .map_err(|err| HelperError::ReplacementHashMismatch(err.to_string()))?;
        if !actual.eq_ignore_ascii_case(expected) {
            eprintln!("update: staged file hash mismatch (expected {expected}, got {actual})");
            let _ = std::fs::remove_file(replacement);
            return Err(HelperError::ReplacementHashMismatch(format!(
                "expected {expected}, got {actual}"
            )));
        }
        eprintln!("update: staged file re-verified before replacement");
    }

    // 준비·동기화 후 교체: 준비 실패는 설치본을 건드리지 않는다.
    PreparedInstall::prepare(current, replacement, options.expected_sha256.as_deref())?.commit()?;
    let backup = backup_path_for(current);
    let _ = std::fs::remove_file(replacement);

    // 6. 요청 시 새 버전 실행.
    if relaunch {
        let mut cmd = Command::new(current);
        cmd.args(&options.relaunch_args);
        if let Err(err) = launch_verified(&mut cmd, options.readiness_timeout) {
            eprintln!("update: new app did not become ready, rolling back: {err}");
            restore_previous_version(current)?;
            return Err(HelperError::RelaunchFailed(err));
        }
    }

    // 7. 백업 정리.
    let _ = std::fs::remove_file(&backup);
    let _ = std::fs::remove_file(backup_hash_path_for(current));
    eprintln!("update: self-update completed successfully");
    Ok(())
}

/// 새 버전 앱이 기동 직후 기록해야 하는 준비 체류 시간.
/// 헬퍼는 준비 파일 확인 후 250ms 동안 생존을 요구하므로, 여유 있게 둔다.
pub const READINESS_DWELL: Duration = Duration::from_secs(3);

/// 헬퍼가 건넨 준비 handshake에 응답한다.
///
/// `QT6ADB_UPDATE_READY_FILE` 환경변수가 있으면 자신의 pid를 파일에 기록하고
/// `true`를 돌려준다. 헬퍼(`launch_verified`)는 파일 확인 후 250ms 생존을
/// 요구하므로, 응답 후에는 잠시 체류한다 — 기본 1회성 shadow처럼 바로
/// 종료하면 "app exited before readiness"로 롤백된다.
/// 응답 후 환경변수는 지워서 자식 프로세스로 새지 않게 한다.
///
/// 앱 진입점(`main` 맨 앞)에서 호출해야 한다. 업데이트 교체 직후가 아니라면
/// 환경변수가 없으므로 즉시 `false`로 복귀하며 평소 실행에는 영향이 없다.
pub fn signal_update_readiness_if_requested() -> bool {
    signal_update_readiness_with_dwell(READINESS_DWELL)
}

fn signal_update_readiness_with_dwell(dwell: Duration) -> bool {
    let Ok(path) = std::env::var(READY_FILE_ENV) else {
        return false;
    };
    if path.is_empty() {
        return false;
    }
    if std::fs::write(&path, std::process::id().to_string()).is_err() {
        return false;
    }
    // Rust 2024: env mutation is unsafe (multi-threaded process-wide state).
    unsafe {
        std::env::remove_var(READY_FILE_ENV);
    }
    std::thread::sleep(dwell);
    true
}

/// 헬퍼가 소유한 디렉토리에서 준비 handshake를 확인한다.
/// 다른 프로세스의 준비 파일이 이번 실행을 승인할 수 없다.
fn launch_verified(cmd: &mut Command, timeout: Option<Duration>) -> Result<(), String> {
    let Some(timeout) = timeout else {
        return cmd.spawn().map(|_| ()).map_err(|e| e.to_string());
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("qt6adb-ready-{stamp}-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("ready");
    let result = (|| {
        sanitize_command_env(cmd);
        let mut child = cmd
            .env(READY_FILE_ENV, &path)
            .spawn()
            .map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + timeout;
        let mut acknowledged: Option<std::time::Instant> = None;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Err(format!("app exited before readiness: {status}")),
                Ok(None) => {}
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(err.to_string());
                }
            }
            if std::fs::read_to_string(&path)
                .ok()
                .is_some_and(|s| s == child.id().to_string())
            {
                let at = acknowledged.get_or_insert_with(std::time::Instant::now);
                if at.elapsed() >= Duration::from_millis(250) {
                    return Ok(());
                }
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("app readiness timed out".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_signal_contract() {
        // 환경변수가 없으면 즉시 false (평소 실행 무영향).
        unsafe {
            std::env::remove_var(READY_FILE_ENV);
        }
        assert!(!signal_update_readiness_with_dwell(Duration::ZERO));
        // 환경변수가 있으면 자기 pid 기록 + 변수 제거.
        let dir = std::env::temp_dir().join(format!("qt6adb-ready-ut-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("ready");
        let _ = std::fs::remove_file(&path);
        unsafe {
            std::env::set_var(READY_FILE_ENV, &path);
        }
        assert!(signal_update_readiness_with_dwell(Duration::ZERO));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            std::process::id().to_string()
        );
        assert!(std::env::var(READY_FILE_ENV).is_err());
        // 기록 실패(잘못된 경로)하면 false.
        unsafe {
            std::env::set_var(READY_FILE_ENV, "");
        }
        assert!(!signal_update_readiness_with_dwell(Duration::ZERO));
        unsafe {
            std::env::remove_var(READY_FILE_ENV);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 준비 파일을 기록하고 살아남는 자식은 승인된다 (프로덕션 경로).
    #[test]
    #[cfg(windows)]
    fn launch_verified_accepts_ready_child() {
        let mut cmd = Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            "[System.IO.File]::WriteAllText($env:QT6ADB_UPDATE_READY_FILE, \"$pid\"); Start-Sleep -Seconds 5",
        ]);
        assert!(launch_verified(&mut cmd, Some(Duration::from_secs(30))).is_ok());
    }

    /// 준비 없이 종료하는 자식은 롤백 사유(RelaunchFailed의 원인)가 된다.
    #[test]
    #[cfg(windows)]
    fn launch_verified_rejects_silent_exiting_child() {
        let mut cmd = Command::new("cmd");
        cmd.args(["/c", "exit 0"]);
        let err = launch_verified(&mut cmd, Some(Duration::from_secs(30))).unwrap_err();
        assert!(err.contains("app exited before readiness"), "{err}");
    }

    /// 즉시 죽는 이전 버전은 재실행 성공으로 보고하지 않는다.
    #[test]
    #[cfg(windows)]
    fn relaunch_reports_early_exit_as_failure() {
        let comspec =
            std::env::var("ComSpec").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into());
        assert!(!relaunch_previous(
            Path::new(&comspec),
            &["/c".to_string(), "exit 3".to_string()],
        ));
    }

    /// 유예 시간을 넘겨 살아남은 이전 버전은 성공으로 보고한다.
    #[test]
    #[cfg(windows)]
    fn relaunch_reports_surviving_child_as_success() {
        let comspec =
            std::env::var("ComSpec").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into());
        // ping 6회 ≈ 5초 > 유예 2초. timeout.exe는 stdin 리다이렉션 시 즉시
        // 종료되므로(테스트 하네스 환경) ping을 쓴다.
        assert!(relaunch_previous(
            Path::new(&comspec),
            &[
                "/c".to_string(),
                "ping".to_string(),
                "-n".to_string(),
                "6".to_string(),
                "127.0.0.1".to_string(),
                ">".to_string(),
                "nul".to_string(),
            ],
        ));
    }
}
