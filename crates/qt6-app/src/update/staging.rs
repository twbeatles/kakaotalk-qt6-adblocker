//! 스테이징·헬퍼 실행 (참조 `updater/staging.rs` 이식).
//!
//! 변경점: 헬퍼명 `qt6-updater.exe`, 스테이징 접두사 독립명,
//! 재실행 인자 전달 없음: 이전 실행의 플래그(`--apply`, `--no-reflow` 등)를
//! 계승하지 않는다. 새 버전은 인자 없는 기본 실행(트레이 상주)으로 뜨고,
//! 차단 여부는 설정에 저장된 사용자 의도(`blocking_enabled`)를 따른다.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use super::error::UpdateError;
use super::http::download_and_verify;
use super::model::{
    HELPER_FILE_NAME, STAGING_SEQ, StagedUpdate, UPDATE_IN_PROGRESS, UpdateManifest,
};

pub fn try_begin_update() -> bool {
    UPDATE_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

pub fn end_update() {
    UPDATE_IN_PROGRESS.store(false, Ordering::SeqCst);
}

/// 프로세스 간 업데이트 락 (`%TEMP%/qt6adb-update.lock`).
/// 2시간 이상 된 락은 죽은 프로세스의 잔재로 보고 회수한다.
pub fn update_lock_path() -> PathBuf {
    std::env::temp_dir().join("qt6adb-update.lock")
}

fn lock_is_stale(path: &Path) -> bool {
    let age = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|d| d.as_secs())
        .unwrap_or(u64::MAX);
    age > 2 * 3600
}

/// 락 획득. 이미 진행 중이면 `Err`, 죽은 락이면 회수 후 `Ok(가드)`.
pub fn acquire_update_lock() -> Result<UpdateLock, UpdateError> {
    let path = update_lock_path();
    if path.exists() && !lock_is_stale(&path) {
        return Err(UpdateError::Message(
            "다른 업데이트가 이미 진행 중입니다.".into(),
        ));
    }
    // 죽은 락 회수 후 배타 생성.
    let _ = std::fs::remove_file(&path);
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut f) => {
            use std::io::Write as _;
            let _ = writeln!(f, "pid={}", std::process::id());
            Ok(UpdateLock { path })
        }
        Err(_) => Err(UpdateError::Message(
            "다른 업데이트가 이미 진행 중입니다.".into(),
        )),
    }
}

/// RAII 락 가드. drop 시 락 파일을 지운다.
pub struct UpdateLock {
    path: PathBuf,
}

impl UpdateLock {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 헬퍼에게 인계하는 경우: 가드를 해제하지 않고 경로만 넘긴다.
    /// 헬퍼가 교체 완료(또는 실패 확정) 시 락 파일을 지운다.
    pub fn leak(self) -> PathBuf {
        let path = self.path.clone();
        std::mem::forget(self);
        path
    }
}

impl Drop for UpdateLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// 24시간 이상 된 스테이징 잔재를 치운다. 사용 중인 파일은 건너뛴다.
pub fn sweep_stale_staging() {
    let dir = std::env::temp_dir();
    let entries = std::fs::read_dir(&dir)
        .map(|r| r.collect::<Vec<_>>())
        .unwrap_or_default();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_ours = name.starts_with("kakaotalk-qt6-adblocker-update_")
            || name.starts_with("qt6-updater_helper_")
            || name.starts_with(".qt6adb-install-");
        if !is_ours {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .map(|d| d.as_secs() > 24 * 3600)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn update_in_progress() -> bool {
    UPDATE_IN_PROGRESS.load(Ordering::SeqCst)
}

/// 24시간 이상 된 설치 임시본(`.qt6adb-install-*.tmp`)을 치운다.
/// 프로세스 kill로 `PendingFile` Drop이 실행되지 않은 잔재용이다.
/// `%TEMP%`가 아닌 실행 파일 옆 폴더를 대상으로 한다.
pub fn sweep_stale_install_temps(dir: &Path) {
    let entries = std::fs::read_dir(dir)
        .map(|r| r.collect::<Vec<_>>())
        .unwrap_or_default();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with(".qt6adb-install-") && name.ends_with(".tmp")) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .map(|d| d.as_secs() > 24 * 3600)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// 업데이트 후 재실행에 넘길 플래그. 현재는 전달하지 않는다.
/// `--apply` 같은 변경 플래그가 업데이트를 계기로 자동 재개되면 안 된다.
pub fn relaunch_args_from<I, S>(_args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    Vec::new()
}

/// 앱 폴더에서만 헬퍼를 찾는다 (출시 경로).
fn resolve_helper_in_dir(dir: &Path) -> Option<PathBuf> {
    let cand = dir.join(HELPER_FILE_NAME);
    helper_looks_valid(&cand).then_some(cand)
}

pub fn resolve_helper(current_exe: &Path) -> Result<PathBuf, UpdateError> {
    let current_dir = current_exe.parent().unwrap_or_else(|| Path::new("."));
    if let Some(found) = resolve_helper_in_dir(current_dir) {
        return Ok(found);
    }
    // 개발 빌드에서만 소스 트리 산출물을 허용한다. 출시 패키지의 헬퍼
    // 누락을 개발 산출물로 가리지 않기 위함이다.
    if cfg!(debug_assertions) {
        let candidates = [
            current_dir.join("target/release").join(HELPER_FILE_NAME),
            current_dir.join("target/debug").join(HELPER_FILE_NAME),
            current_dir.join("../target/release").join(HELPER_FILE_NAME),
            current_dir.join("../target/debug").join(HELPER_FILE_NAME),
            current_dir
                .join("../../target/release")
                .join(HELPER_FILE_NAME),
            current_dir
                .join("../../target/debug")
                .join(HELPER_FILE_NAME),
        ];
        for cand in &candidates {
            if helper_looks_valid(cand) {
                return Ok(cand.clone());
            }
        }
    }
    Err(UpdateError::Message(
        "qt6-updater.exe 헬퍼 바이너리를 찾을 수 없습니다. 앱과 같은 폴더에 함께 두세요.".into(),
    ))
}

fn helper_looks_valid(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    bytes.len() >= 2 && bytes[0] == b'M' && bytes[1] == b'Z'
}

pub fn unique_staging_path(prefix: &str, version: &str) -> PathBuf {
    let seq = STAGING_SEQ.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "{prefix}_{version}_{}_{}.exe",
        std::process::id(),
        unix_now_nanos(seq),
    ))
}

fn unix_now_nanos(seq: u64) -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() + seq as u128)
        .unwrap_or(seq as u128)
}

pub fn stage_helper(src: &Path) -> Result<PathBuf, UpdateError> {
    let dest = unique_staging_path("qt6-updater", "helper");
    std::fs::copy(src, &dest)
        .map_err(|err| UpdateError::Message(format!("업데이트 헬퍼 준비 실패: {err}")))?;
    Ok(dest)
}

/// 호환되지 않는 구 헬퍼를 앱 종료 전에 거부한다. 프로브는 유한 대기 후 회수한다.
pub fn verify_helper_protocol(helper: &Path) -> Result<(), UpdateError> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(helper);
    cmd.arg("--protocol-version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    sanitize_child_command(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let failed = || {
        UpdateError::Message(
            "업데이트 헬퍼가 호환되지 않습니다. 최신 ZIP의 앱과 qt6-updater.exe를 함께 설치하세요."
                .into(),
        )
    };
    let mut child = cmd.spawn().map_err(|_| failed())?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed());
            }
        }
    }
    let output = child.wait_with_output().map_err(|_| failed())?;
    if output.status.success()
        && String::from_utf8_lossy(&output.stdout).trim() == qt6_updater::HELPER_PROTOCOL
    {
        Ok(())
    } else {
        Err(failed())
    }
}

pub fn prepare_update(manifest: &UpdateManifest) -> Result<StagedUpdate, UpdateError> {
    sweep_stale_staging();
    let lock = acquire_update_lock()?;
    let current_exe = std::env::current_exe()
        .map_err(|e| UpdateError::Message(format!("현재 실행 파일 경로 확인 실패: {e}")))?;
    if let Some(dir) = current_exe.parent() {
        sweep_stale_install_temps(dir);
    }
    let helper_src = match resolve_helper(&current_exe) {
        Ok(h) => h,
        Err(e) => {
            drop(lock);
            return Err(e);
        }
    };
    let helper = match stage_helper(&helper_src) {
        Ok(h) => h,
        Err(e) => {
            drop(lock);
            return Err(e);
        }
    };
    if let Err(err) = verify_helper_protocol(&helper) {
        let _ = std::fs::remove_file(&helper);
        drop(lock);
        return Err(err);
    }
    let replacement = unique_staging_path("kakaotalk-qt6-adblocker-update", &manifest.version);
    if let Err(err) = download_and_verify(manifest, &replacement) {
        let _ = std::fs::remove_file(&helper);
        let _ = std::fs::remove_file(&replacement);
        drop(lock);
        return Err(err);
    }
    // 락 파일은 헬퍼가 교체 완료/실패 확정 시 지운다 (--lock-file 인계).
    let lock_path = lock.leak();
    Ok(StagedUpdate {
        helper,
        current_exe,
        replacement,
        sha256: manifest.sha256.clone(),
        lock_path,
        relaunch_args: relaunch_args_from(std::env::args().skip(1)),
    })
}

/// 자식에게 새면 안 되는 마커: 헬퍼 handshake + PyInstaller 잔재.
pub fn should_strip_child_env_var(name: &str) -> bool {
    name == qt6_updater::READY_FILE_ENV
        || name == "_MEIPASS"
        || name.starts_with("_PYI_")
        || name.starts_with("_MEI_")
}

fn sanitize_child_command(cmd: &mut std::process::Command) {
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

pub fn launch_helper(staged: &StagedUpdate) -> Result<(), UpdateError> {
    let pid = std::process::id();
    let mut cmd = std::process::Command::new(&staged.helper);
    sanitize_child_command(&mut cmd);
    cmd.arg("--pid")
        .arg(pid.to_string())
        .arg("--current")
        .arg(&staged.current_exe)
        .arg("--replacement")
        .arg(&staged.replacement)
        .arg("--lock-file")
        .arg(&staged.lock_path);
    if !staged.sha256.is_empty() {
        cmd.arg("--sha256").arg(&staged.sha256);
    }
    for arg in &staged.relaunch_args {
        cmd.arg("--relaunch-arg").arg(arg);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }

    cmd.spawn()
        .map_err(|e| UpdateError::Message(format!("업데이트 헬퍼 실행 실패: {e}")))?;
    Ok(())
}

/// 헬퍼를 시작하지 못했으면 스테이징 파일을 지운다 (%TEMP% 누적 방지).
pub fn discard_staged(staged: &StagedUpdate) {
    let _ = std::fs::remove_file(&staged.helper);
    let _ = std::fs::remove_file(&staged.replacement);
    let _ = std::fs::remove_file(&staged.lock_path);
}

pub fn apply_update(manifest: &UpdateManifest) -> Result<(), UpdateError> {
    let staged = prepare_update(manifest)?;
    if let Err(err) = launch_helper(&staged) {
        discard_staged(&staged);
        return Err(err);
    }
    Ok(())
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relaunch_args_are_never_inherited() {
        // 업데이트를 계기로 --apply 등이 자동 재개되면 안 된다.
        assert!(relaunch_args_from(["--apply"]).is_empty());
        assert!(relaunch_args_from(Vec::<&str>::new()).is_empty());
    }

    #[test]
    fn unique_staging_paths_differ() {
        let left = unique_staging_path("kakaotalk-qt6-adblocker-update", "0.2.0");
        let right = unique_staging_path("kakaotalk-qt6-adblocker-update", "0.2.0");
        assert_ne!(left, right);
        assert!(
            left.file_name()
                .unwrap()
                .to_string_lossy()
                .contains("0.2.0")
        );
    }

    #[test]
    fn resolve_helper_rejects_temp_placeholder_and_accepts_mz() {
        let dir =
            std::env::temp_dir().join(format!("qt6adb_helper_resolve_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake_app = dir.join("app.exe");
        std::fs::write(&fake_app, b"MZ-app").unwrap();
        assert!(resolve_helper(&fake_app).is_err());

        let helper = dir.join("qt6-updater.exe");
        std::fs::write(&helper, b"MZ-helper-bytes").unwrap();
        let found = resolve_helper(&fake_app).unwrap();
        assert_eq!(found, helper);
        assert!(
            verify_helper_protocol(&helper).is_err(),
            "MZ header alone is not protocol compatibility"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_helper_in_dir_ignores_non_mz() {
        let dir = std::env::temp_dir().join(format!("qt6adb_helper_indir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(resolve_helper_in_dir(&dir).is_none());
        std::fs::write(dir.join("qt6-updater.exe"), b"not-an-exe").unwrap();
        assert!(resolve_helper_in_dir(&dir).is_none());
        std::fs::write(dir.join("qt6-updater.exe"), b"MZ-helper-bytes").unwrap();
        assert_eq!(
            resolve_helper_in_dir(&dir).unwrap(),
            dir.join("qt6-updater.exe")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_begin_update_is_single_flight() {
        end_update();
        assert!(try_begin_update());
        assert!(!try_begin_update());
        assert!(update_in_progress());
        end_update();
        assert!(!update_in_progress());
    }

    #[test]
    fn update_lock_is_exclusive_until_dropped() {
        // 전역 락 파일을 쓰므로 순차 수행한다 (병렬 테스트와 경합 방지).
        let guard = acquire_update_lock().expect("first lock");
        assert!(acquire_update_lock().is_err());
        drop(guard);
        let guard2 = acquire_update_lock().expect("reacquire after drop");
        drop(guard2);
    }

    #[test]
    fn sweep_stale_staging_never_panics() {
        sweep_stale_staging();
    }

    #[test]
    fn sweep_stale_install_temps_keeps_fresh_and_foreign() {
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("qt6adb_install_sweep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stale = dir.join(".qt6adb-install-1-2.tmp");
        let fresh = dir.join(".qt6adb-install-3-4.tmp");
        let foreign = dir.join("app.exe.old");
        std::fs::write(&stale, b"x").unwrap();
        std::fs::write(&fresh, b"x").unwrap();
        std::fs::write(&foreign, b"x").unwrap();
        // 25시간 전으로 되돌린다.
        let old = SystemTime::now() - Duration::from_secs(25 * 3600);
        std::fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(old)
            .unwrap();
        sweep_stale_install_temps(&dir);
        assert!(!stale.exists(), "stale install temp must be swept");
        assert!(fresh.exists(), "fresh install temp must survive");
        assert!(foreign.exists(), "foreign files must survive");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
