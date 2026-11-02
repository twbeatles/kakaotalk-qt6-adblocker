//! 앱 설정 저장소: 원자적 저장 + 손상 시 자가 치유.
//!
//! 저장 실패·손상은 조용히 기본값으로 복구하고, 원본 손상본은
//! `.corrupt-<ts>.bak`으로 보존한다 (관찰 도구의 설정이 광고 판정을
//! 망가뜨리지 않는다).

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub schema_version: u32,
    /// 로그인 자동 시작을 원하는가 (사용자 의도의 사본).
    /// 등록 여부 표시의 기준은 레지스트리(`HKCU\...\Run`)다. 이 값은 상주
    /// 시작 때 깨진 등록(Missing·Stale)을 자가 복구할지 정하는 데만 쓴다.
    /// 등록·해제·`--startup-status` 때 레지스트리에 맞춰 갱신된다.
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
    /// 불러오기. 없거나 손상됐으면 기본값 (+ 손상본 백업).
    pub fn load(path: &Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => return Self::default(),
        };
        match serde_json::from_str::<Self>(&text) {
            Ok(s) if s.schema_version == SETTINGS_SCHEMA_VERSION => s,
            _ => {
                let bak = path.with_extension(format!(
                    "corrupt-{}.bak",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0)
                ));
                let _ = std::fs::rename(path, bak);
                prune_corrupt_backups(path);
                Self::default()
            }
        }
    }

    /// 원자적 저장: 임시파일 + rename.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text =
            serde_json::to_string_pretty(self).map_err(|e| std::io::Error::other(e.to_string()))?;
        let tmp = unique_tmp(path);
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn corrupt_settings_self_heal() {
        let dir = std::env::temp_dir().join(format!("qt6adb-settings-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("s.json");
        std::fs::write(&path, b"{not json").unwrap();
        let s = AppSettings::load(&path);
        assert!(!s.watch_on_startup);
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
        assert!(AppSettings::load(&path).watch_on_startup);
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
        let s = AppSettings::load(&path);
        assert!(s.watch_on_startup);
        assert!(s.blocking_enabled);
        AppSettings {
            blocking_enabled: false,
            ..s
        }
        .save(&path)
        .unwrap();
        assert!(!AppSettings::load(&path).blocking_enabled);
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
        let loaded = AppSettings::load(&path);
        assert!(loaded.watch_on_startup);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
