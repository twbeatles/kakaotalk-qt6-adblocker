//! 스테이징 경로·헬퍼 해석 (SRP: 임시 경로 발급과 헬퍼 탐색·검증만 담당).
//!
//! 실제 다운로드·실행은 형제 모듈(`super::super::http`·`super::launch`)에
//! 위임한다 (DIP).

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use super::super::error::UpdateError;
use super::super::model::{HELPER_FILE_NAME, STAGING_SEQ};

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
    super::launch::sanitize_child_command(&mut cmd);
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
}
