//! 스테이징 조립·헬퍼 실행 (SRP: 준비→실행→정리의 순서만 담당).
//!
//! 락·청소·헬퍼 해석의 상세는 형제 모듈에 위임한다 (DIP). `prepare_update`
//! 실패는 설치본을 건드리지 않고, 실행 실패는 스테이징을 치운다.

use super::super::error::UpdateError;
use super::super::model::{StagedUpdate, UpdateManifest};
use super::helper::relaunch_args_from;
use super::sweep::{sweep_stale_install_temps, sweep_stale_staging};

/// 자식에게 새면 안 되는 마커: 헬퍼 handshake + PyInstaller 잔재.
pub fn should_strip_child_env_var(name: &str) -> bool {
    name == qt6_updater::READY_FILE_ENV
        || name == "_MEIPASS"
        || name.starts_with("_PYI_")
        || name.starts_with("_MEI_")
}

pub(crate) fn sanitize_child_command(cmd: &mut std::process::Command) {
    let polluted: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| should_strip_child_env_var(k))
        .collect();
    for key in polluted {
        cmd.env_remove(&key);
    }
    for key in [
        qt6_updater::READY_FILE_ENV,
        "_MEIPASS",
        "_MEIPASS2",
        "_PYI_APPLICATION_HOME_DIR",
        "_PYI_ARCHIVE_FILE",
        "_PYI_PARENT_PROCESS_LEVEL",
        "_MEI_TMPDIR",
    ] {
        cmd.env_remove(key);
    }
}

/// `relaunch`: 실행 중이던 상주 감시기를 멈췄으면 교체 후 다시 실행한다.
/// 상주가 없던 콘솔 `--update`는 `false`로 헬퍼에 `--no-relaunch`를 넘긴다.
pub fn prepare_update(
    manifest: &UpdateManifest,
    relaunch: bool,
) -> Result<StagedUpdate, UpdateError> {
    use super::super::http::download_and_verify;

    let current_exe = std::env::current_exe()
        .map_err(|e| UpdateError::Message(format!("현재 실행 파일 경로 확인 실패: {e}")))?;
    let install_lock = qt6_updater::acquire_install_lock(&current_exe)
        .map_err(|err| UpdateError::Message(format!("업데이트 락을 확보하지 못했습니다: {err}")))?;
    sweep_stale_staging();
    if let Some(dir) = current_exe.parent() {
        sweep_stale_install_temps(dir);
    }
    // 옆 폴더 사본 우선, 없으면 앱 내장 사본으로 복구한다.
    // 호환성은 아래 프로토콜 프로브가 보증한다.
    let helper = super::helper::ensure_staged_helper(&current_exe)?;
    let replacement =
        super::helper::unique_staging_path("kakaotalk-qt6-adblocker-update", &manifest.version);
    if let Err(err) = download_and_verify(manifest, &replacement) {
        let _ = std::fs::remove_file(&helper);
        let _ = std::fs::remove_file(&replacement);
        return Err(err);
    }
    Ok(StagedUpdate {
        helper,
        current_exe,
        replacement,
        sha256: manifest.sha256.clone(),
        install_lock,
        relaunch,
        relaunch_args: relaunch_args_from(std::env::args().skip(1)),
    })
}

/// 헬퍼를 시작하지 못했으면 스테이징 파일을 지운다 (%TEMP% 누적 방지).
pub fn discard_staged(staged: &StagedUpdate) {
    let _ = std::fs::remove_file(&staged.helper);
    let _ = std::fs::remove_file(&staged.replacement);
}

/// 헬퍼 명령줄 인자 (`--no-relaunch` 포함). 단위 테스트가 플래그 전달을
/// 고정한다. `qt6-updater`는 `--no-relaunch`을 받으면 교체 후 재실행하지
/// 않는다 (`crates/qt6-updater/src/main.rs`의 `no_relaunch` 참조).
pub(crate) fn helper_argv(staged: &StagedUpdate, pid: u32) -> Vec<std::ffi::OsString> {
    let mut args = vec![
        "--pid".into(),
        pid.to_string().into(),
        "--current".into(),
        staged.current_exe.as_os_str().to_owned(),
        "--replacement".into(),
        staged.replacement.as_os_str().to_owned(),
        "--inherited-update-lock".into(),
    ];
    if !staged.sha256.is_empty() {
        args.push("--sha256".into());
        args.push(staged.sha256.as_str().into());
    }
    if !staged.relaunch {
        args.push("--no-relaunch".into());
    }
    for arg in &staged.relaunch_args {
        args.push("--relaunch-arg".into());
        args.push(arg.as_str().into());
    }
    args
}

pub fn launch_helper(staged: &StagedUpdate) -> Result<(), UpdateError> {
    let pid = std::process::id();
    let mut cmd = std::process::Command::new(&staged.helper);
    sanitize_child_command(&mut cmd);
    let install_lock = staged
        .install_lock
        .try_clone()
        .map_err(|e| UpdateError::Message(format!("업데이트 락 인계 실패: {e}")))?;
    cmd.stdin(install_lock).args(helper_argv(staged, pid));

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }

    cmd.spawn()
        .map_err(|e| UpdateError::Message(format!("업데이트 헬퍼 실행 실패: {e}")))?;
    Ok(())
}

/// On a regular launch, finish rollback before the app begins a watch session.
#[cfg(windows)]
pub fn launch_pending_recovery() -> Result<bool, UpdateError> {
    use std::os::windows::process::CommandExt as _;
    if std::env::var_os(qt6_updater::READY_FILE_ENV).is_some() {
        return Ok(false);
    }
    let current =
        std::env::current_exe().map_err(|error| UpdateError::Message(error.to_string()))?;
    let pending = qt6_updater::has_pending_install(&current)
        .map_err(|error| UpdateError::Message(error.to_string()))?;
    if !pending {
        return Ok(false);
    }
    let lock = qt6_updater::acquire_install_lock(&current)
        .map_err(|error| UpdateError::Message(error.to_string()))?;
    if !qt6_updater::has_pending_install(&current)
        .map_err(|error| UpdateError::Message(error.to_string()))?
    {
        return Ok(false);
    }
    let helper = super::helper::ensure_staged_helper(&current)?;
    let mut command = std::process::Command::new(&helper);
    sanitize_child_command(&mut command);
    let launch = command
        .creation_flags(0x0800_0000)
        .stdin(lock)
        .args(["--recover", "--inherited-update-lock", "--pid"])
        .arg(std::process::id().to_string())
        .arg("--current")
        .arg(&current)
        .spawn();
    if let Err(error) = launch {
        let _ = std::fs::remove_file(helper);
        return Err(UpdateError::Message(error.to_string()));
    }
    Ok(true)
}

pub fn apply_update(manifest: &UpdateManifest, relaunch: bool) -> Result<(), UpdateError> {
    let staged = prepare_update(manifest, relaunch)?;
    if let Err(err) = launch_helper(&staged) {
        discard_staged(&staged);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staged(relaunch: bool) -> StagedUpdate {
        StagedUpdate {
            helper: std::path::PathBuf::from("helper.exe"),
            current_exe: std::path::PathBuf::from("current.exe"),
            replacement: std::path::PathBuf::from("replacement.exe"),
            sha256: "ab".repeat(32),
            install_lock: std::fs::File::open(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
            )
            .unwrap(),
            relaunch,
            relaunch_args: Vec::new(),
        }
    }

    #[test]
    fn no_relaunch_flag_follows_staged_relaunch() {
        // 상주가 없던 콘솔 `--update`는 헬퍼가 다시 띄우지 않는다.
        assert!(
            helper_argv(&staged(false), 1)
                .iter()
                .any(|arg| arg == "--no-relaunch")
        );
        // 트레이·실행 중 상주 설치 경로는 종전대로 재실행한다.
        assert!(
            !helper_argv(&staged(true), 1)
                .iter()
                .any(|arg| arg == "--no-relaunch")
        );
    }
}
