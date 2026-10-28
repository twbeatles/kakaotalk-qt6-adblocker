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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub schema_version: u32,
    /// 로그인 시 상주 관찰(`--watch` 섀도우) 자동 시작 여부.
    /// 자동 `--apply`는 지원하지 않는다: 은닉은 항상 명시적 실행에서만.
    pub watch_on_startup: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            watch_on_startup: false,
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
