//! 셀프 업데이트 헬퍼 (참조 저장소 `kakao-updater/src/lib.rs` 이식).
//!
//! 원본: `D:\twbeatles-repos\kakaotalk-pc-adblock-py`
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
pub use transaction::{restore_previous_version, PreparedInstall};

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
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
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

/// `current`(실패·롤백 후 이전 버전)를 시작한다.
/// 자식에게 handshake/부트로더 마커가 새지 않도록 환경을 살균한다.
pub fn relaunch_previous(current: &Path, args: &[String]) -> bool {
    if !current.is_file() {
        return false;
    }
    let mut cmd = Command::new(current);
    cmd.args(args);
    sanitize_command_env(&mut cmd);
    match cmd.spawn() {
        Ok(_) => {
            eprintln!(
                "relaunch: relaunched previous version {}",
                current.display()
            );
            true
        }
        Err(err) => {
            eprintln!("relaunch: failed to start previous version: {err}");
            false
        }
    }
}

/// 설치된 실행 파일 옆의 표준 백업 (`app.exe` → `app.exe.old`).
/// 고정 이름 하나로 복구를 예측 가능하게 한다.
pub fn backup_path_for(current: &Path) -> PathBuf {
    current.with_extension("exe.old")
}

/// 자식 프로세스 환경에서 제거해야 하는 변수인지.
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
    eprintln!("update: self-update completed successfully");
    Ok(())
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
