//! 앱 설정 저장소: 원자적 저장 + 손상 시 자가 치유.
//! Read errors are explicit. Damaged bytes are quarantined before edits can resume.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_tmp(path: &Path) -> std::path::PathBuf {
    let seq = SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
    path.with_extension(format!("tmp-{}-{seq}", std::process::id()))
}

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
/// 손상 백업 보관 상한. 진단용으로 최신만 남긴다.
pub const MAX_CORRUPT_BACKUPS: usize = 3;

/// 오래된 손상 백업을 지운다. 파일명에 epoch 초가 들어가므로 사전순이 시간순이다.
fn prune_corrupt_backups(path: &Path) {
    let Some(parent) = path.parent() else {
        return;
    };
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return;
    };
    let prefix = format!("{stem}.corrupt-");
    let mut baks: Vec<std::fs::DirEntry> = std::fs::read_dir(parent)
        .map(|r| r.filter_map(|e| e.ok()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|e: &std::fs::DirEntry| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".bak"))
        })
        .collect();
    baks.sort_by_key(|e| e.file_name());
    while baks.len() > MAX_CORRUPT_BACKUPS {
        let _ = std::fs::remove_file(baks[0].path());
        baks.remove(0);
    }
}

/// 손상 파일을 `<stem>.corrupt-<ts>.bak`으로 옮기고 오래된 백업을 정리한다.
#[doc(hidden)]
pub fn quarantine_corrupt(path: &Path) -> std::io::Result<()> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::fs::rename(path, path.with_extension(format!("corrupt-{stamp}.bak")))?;
    prune_corrupt_backups(path);
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub schema_version: u32,
    /// 로그인 자동 시작을 원하는가 (사용자 의도의 사본).
    /// 등록 여부 표시의 기준은 레지스트리(`HKCU\...\Run`)다. 이 값은 상주
    /// 시작 때 깨진 등록(Missing·Stale)을 자가 복구할지 정하는 데만 쓴다.
    /// 등록과 해제에서 갱신된다. 상태 조회는 읽기 전용이다.
    pub watch_on_startup: bool,
    /// 트레이 상주의 차단 의도 (트레이 [차단 켜기/끄기]의 영속값).
    /// 로그인 자동 시작·업데이트 후 재실행·더블클릭 모두 이 값으로 시작해
    /// 등록 명령줄이 의도를 따로 고정하지 않는다. 구버전 파일은 켜짐으로 본다.
    #[serde(default = "default_blocking_enabled")]
    pub blocking_enabled: bool,
}

fn default_blocking_enabled() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            watch_on_startup: false,
            blocking_enabled: default_blocking_enabled(),
        }
    }
}

impl AppSettings {
    /// Serialize the complete read-modify-write, including across processes.
    pub fn update(path: &Path, edit: impl FnOnce(&mut Self)) -> std::io::Result<()> {
        Self::try_update(path, |settings| {
            edit(settings);
            Ok(())
        })
    }

    pub fn try_update(
        path: &Path,
        edit: impl FnOnce(&mut Self) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        #[cfg(windows)]
        return Self::with_lock(path, || {
            let mut settings = Self::load(path)?;
            edit(&mut settings)?;
            settings.save(path)
        });
        #[cfg(not(windows))]
        Self::update_with_guard(path, edit, || Ok(()))
    }

    /// Use an explicit mutex name for a settings transaction over fixture files.
    #[cfg(windows)]
    #[doc(hidden)]
    pub fn update_with_named_mutex(
        path: &Path,
        name: &str,
        edit: impl FnOnce(&mut Self),
    ) -> std::io::Result<()> {
        let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        Self::update_with_guard(
            path,
            |settings| {
                edit(settings);
                Ok(())
            },
            || qt6_win32::ConfigMutex::acquire_named(windows::core::PCWSTR(name.as_ptr())),
        )
    }

    fn update_with_guard<G>(
        path: &Path,
        edit: impl FnOnce(&mut Self) -> std::io::Result<()>,
        lock: impl FnOnce() -> std::io::Result<G>,
    ) -> std::io::Result<()> {
        Self::with_guard(lock, || {
            let mut settings = Self::load(path)?;
            edit(&mut settings)?;
            settings.save(path)
        })
    }

    #[cfg(windows)]
    pub fn with_lock<T>(
        path: &Path,
        action: impl FnOnce() -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        Self::with_guard(
            || qt6_win32::ConfigMutex::acquire_cross_session().map(|(guard, _)| guard),
            || {
                let _file_lock = settings_file_lock(path)?;
                action()
            },
        )
    }

    fn with_guard<T, G>(
        lock: impl FnOnce() -> std::io::Result<G>,
        action: impl FnOnce() -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _local = LOCK
            .lock()
            .map_err(|_| std::io::Error::other("settings lock poisoned"))?;
        let _process = lock()?;
        action()
    }

    pub fn load(path: &Path) -> std::io::Result<Self> {
        match Self::load_existing(path)? {
            Some(settings) => Ok(settings),
            None => Ok(Self::missing_defaults(path)),
        }
    }

    pub fn missing_defaults(path: &Path) -> Self {
        Self {
            blocking_enabled: !has_corrupt_backup(path),
            ..Self::default()
        }
    }

    pub fn load_existing(path: &Path) -> std::io::Result<Option<Self>> {
        use std::io::ErrorKind;
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if let Ok(settings) = serde_json::from_slice::<Self>(&bytes) {
            if settings.schema_version == SETTINGS_SCHEMA_VERSION {
                return Ok(Some(settings));
            }
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "unsupported settings schema",
            ));
        }
        quarantine_corrupt(path)?;
        Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "settings are damaged or unsupported and were quarantined",
        ))
    }

    /// 원자적 저장: 임시파일 + rename.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        save_json(path, self)
    }
}

#[doc(hidden)]
pub fn save_json(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    let tmp = unique_tmp(path);
    let result = (|| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// 손상 격리 백업이 있는가 (읽기 전용: 디렉터리 목록만 본다).
///
/// 설정 파일이 없을 때 트레이가 어떤 기본값으로 시작하는지 자가 점검이
/// 보고하는 데 쓴다. `missing_defaults`와 같은 판정이다.
pub fn has_corrupt_backup(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    let prefix = format!("{stem}.corrupt-");
    path.parent()
        .and_then(|parent| std::fs::read_dir(parent).ok())
        .is_some_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(&prefix) && name.ends_with(".bak"))
            })
        })
}

#[cfg(windows)]
fn settings_file_lock(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let path = path.with_extension("lock");
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_settings_lock_prevents_the_external_change_callback() {
        let path = std::env::temp_dir().join("qt6adb-unavailable-settings-lock.json");
        let error = AppSettings::update_with_guard(
            &path,
            |_| panic!("the edit must be deferred until the guard is acquired"),
            || Err::<(), _>(std::io::Error::from(std::io::ErrorKind::WouldBlock)),
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    }

    fn update_fixture(path: &Path, edit: impl FnOnce(&mut AppSettings)) -> std::io::Result<()> {
        #[cfg(windows)]
        return AppSettings::update_with_named_mutex(
            path,
            &format!(
                "Local\\qt6adb-settings-fixture-{}",
                path.parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
            ),
            edit,
        );
        #[cfg(not(windows))]
        AppSettings::update(path, edit)
    }

    #[test]
    fn concurrent_field_updates_preserve_both_choices() {
        let dir =
            std::env::temp_dir().join(format!("qt6adb-settings-update-{}", std::process::id()));
        let path = dir.join("settings.json");
        AppSettings::default().save(&path).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| update_fixture(&path, |s| s.blocking_enabled = false).unwrap());
            scope.spawn(|| update_fixture(&path, |s| s.watch_on_startup = true).unwrap());
        });
        let settings = AppSettings::load(&path).unwrap();
        assert!(!settings.blocking_enabled);
        assert!(settings.watch_on_startup);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn settings_update_child() {
        let Some(path) = std::env::var_os("QT6ADB_SETTINGS_FIXTURE_PATH") else {
            return;
        };
        let field = std::env::var("QT6ADB_SETTINGS_FIXTURE_FIELD").unwrap();
        for _ in 0..20 {
            update_fixture(Path::new(&path), |s| {
                if field == "blocking" {
                    s.blocking_enabled = false;
                } else {
                    s.watch_on_startup = true;
                }
            })
            .unwrap();
        }
    }

    #[test]
    #[cfg(windows)]
    fn separate_process_field_updates_are_serialized() {
        let dir =
            std::env::temp_dir().join(format!("qt6adb-settings-process-{}", std::process::id()));
        let path = dir.join("settings.json");
        AppSettings::default().save(&path).unwrap();
        let spawn = |field| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "settings::tests::settings_update_child"])
                .env("QT6ADB_SETTINGS_FIXTURE_PATH", &path)
                .env("QT6ADB_SETTINGS_FIXTURE_FIELD", field)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let mut blocking = spawn("blocking");
        let mut startup = spawn("startup");
        assert!(blocking.wait().unwrap().success());
        assert!(startup.wait().unwrap().success());
        let settings = AppSettings::load(&path).unwrap();
        assert!(!settings.blocking_enabled);
        assert!(settings.watch_on_startup);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn failed_rename_removes_temporary_file() {
        let dir =
            std::env::temp_dir().join(format!("qt6adb-settings-failure-{}", std::process::id()));
        let path = dir.join("destination-directory");
        std::fs::create_dir_all(&path).unwrap();
        assert!(AppSettings::default().save(&path).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert!(update_fixture(&path, |s| s.blocking_enabled = false).is_err());
        std::fs::remove_dir(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn corrupt_backups_are_capped() {
        let dir = std::env::temp_dir().join(format!("qt6adb-settings-bak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for ts in [
            1000000000u64,
            1000000001,
            1000000002,
            1000000003,
            1000000004,
        ] {
            std::fs::write(dir.join(format!("s.corrupt-{ts}.bak")), b"{}").unwrap();
        }
        let path = dir.join("s.json");
        std::fs::write(&path, b"{not json").unwrap();
        let _ = AppSettings::load(&path);
        let baks: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_str().is_some_and(|n| n.ends_with(".bak")))
            .collect();
        assert_eq!(baks.len(), 3);
        assert!(baks.iter().any(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| !n.contains("100000000"))
        }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_settings_are_quarantined_and_default_to_observation() {
        let dir = std::env::temp_dir().join(format!("qt6adb-settings-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("s.json");
        let bytes = [0xff, 0xfe, 0x00];
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(
            AppSettings::load(&path).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        let settings = AppSettings::load(&path).unwrap();
        assert!(!settings.watch_on_startup);
        assert!(!settings.blocking_enabled);
        // 손상 백업이 남고 기본값 저장이 동작한다.
        let bak_exists = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains("corrupt-"));
        assert!(bak_exists);
        AppSettings {
            watch_on_startup: true,
            ..Default::default()
        }
        .save(&path)
        .unwrap();
        assert!(AppSettings::load(&path).unwrap().watch_on_startup);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_settings_default_to_blocking_enabled() {
        // 차단 의도 필드가 없던 구버전 파일은 그대로 읽히고 켜짐으로 본다.
        let dir =
            std::env::temp_dir().join(format!("qt6adb-settings-legacy-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("s.json");
        std::fs::write(&path, br#"{"schema_version":1,"watch_on_startup":true}"#).unwrap();
        let s = AppSettings::load(&path).unwrap();
        assert!(s.watch_on_startup);
        assert!(s.blocking_enabled);
        AppSettings {
            blocking_enabled: false,
            ..s
        }
        .save(&path)
        .unwrap();
        assert!(!AppSettings::load(&path).unwrap().blocking_enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_saves_leave_valid_settings() {
        let dir = std::env::temp_dir().join(format!("qt6adb-settings-race-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("s.json");
        std::thread::scope(|s| {
            for _ in 0..8 {
                let path = path.clone();
                s.spawn(move || {
                    for _ in 0..25 {
                        let _ = AppSettings {
                            watch_on_startup: true,
                            ..Default::default()
                        }
                        .save(&path);
                    }
                });
            }
        });
        // 최종 파일은 항상 파싱 가능한 설정이어야 한다 (찢김 없음).
        let loaded = AppSettings::load(&path).unwrap();
        assert!(loaded.watch_on_startup);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
