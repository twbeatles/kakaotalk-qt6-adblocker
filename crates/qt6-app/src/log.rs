//! 파일 로그: 1MB 회전 × 3세대. 개인정보(창 제목·본문)는 기록하지 않는다.

use std::path::Path;

pub const LOG_MAX_BYTES: u64 = 1024 * 1024;
pub const LOG_GENERATIONS: u32 = 3;

fn timestamp() -> String {
    // chrono 없이 UNIX epoch 초로 기록한다.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// 한 줄 기록. 실패는 무시한다 (관찰 도구가 로그 때문에 죽지 않는다).
pub fn log_event(log_path: &Path, event: &str) {
    if let Some(parent) = log_path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    rotate_if_needed(log_path);
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    {
        let _ = writeln!(f, "[{}] {event}", timestamp());
    }
}

fn rotate_if_needed(log_path: &Path) {
    let size = std::fs::metadata(log_path).map(|m| m.len()).unwrap_or(0);
    if size < LOG_MAX_BYTES {
        return;
    }
    // 오래된 세대부터: log.2 삭제 → log.1→log.2 → log→log.1.
    for generation in (1..LOG_GENERATIONS).rev() {
        let older = log_path.with_extension(format!("log.{generation}"));
        if generation == LOG_GENERATIONS - 1 {
            let _ = std::fs::remove_file(&older);
        }
        let newer_src = if generation == 1 {
            log_path.to_path_buf()
        } else {
            log_path.with_extension(format!("log.{}", generation - 1))
        };
        let _ = std::fs::rename(&newer_src, &older);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_caps_generations() {
        let dir = std::env::temp_dir().join(format!("qt6adb-log-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("t.log");
        std::fs::write(&path, vec![b'x'; (LOG_MAX_BYTES + 10) as usize]).unwrap();
        log_event(&path, "after-rotation");
        let count = std::fs::read_dir(&dir).unwrap().count();
        assert!(count <= LOG_GENERATIONS as usize + 1, "count={count}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
