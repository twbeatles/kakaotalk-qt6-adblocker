//! 파일 로그: 1MB 회전 × 3세대. 개인정보(창 제목·본문)는 기록하지 않는다.

use std::path::Path;

pub const LOG_MAX_BYTES: u64 = 1024 * 1024;
pub const LOG_GENERATIONS: u32 = 3;

fn epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 로컬 시각 + epoch 초. 기계 파싱 호환을 위해 epoch를 괄호 안에 남긴다.
/// 비 Windows 빌드는 epoch 폴백을 유지한다.
fn timestamp() -> String {
    let secs = epoch_secs();
    #[cfg(windows)]
    {
        // windows 크레이트의 GetLocalTime으로 로컬 시각을 얻는다 (추가 의존성 없음).
        let local: windows::Win32::Foundation::SYSTEMTIME =
            unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} ({secs})",
            local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute, local.wSecond
        )
    }
    #[cfg(not(windows))]
    {
        format!("{secs}")
    }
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

/// 테스트용 형식 검사: `[본문] event`에서 대괄호 안을 돌려준다.
#[cfg(test)]
fn bracket_of(line: &str) -> &str {
    let start = line.find('[').unwrap_or(0) + 1;
    let end = line.find(']').unwrap_or(line.len());
    &line[start..end]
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

    #[test]
    fn timestamp_keeps_epoch_for_machine_parsing() {
        // epoch 초는 괄호 안에 그대로 남아 기계 파싱과 호환된다.
        let line = format!("[{}] probe", timestamp());
        let body = bracket_of(&line);
        let epoch = body.rsplit(['(', ')']).nth(1).unwrap_or("").trim();
        assert!(
            epoch.chars().all(|c| c.is_ascii_digit()) && !epoch.is_empty(),
            "epoch missing in {line}"
        );
        let parsed: u64 = epoch.parse().expect("epoch parses");
        assert!((parsed as i64 - epoch_secs() as i64).abs() < 120);
    }

    #[test]
    #[cfg(windows)]
    fn timestamp_starts_with_local_datetime() {
        // 로컬 시각부는 자릿수·구분자를 고정한다: YYYY-MM-DD HH:MM:SS (epoch).
        let body = timestamp();
        let date = &body[0..19];
        assert_eq!(&date[4..5], "-");
        assert_eq!(&date[7..8], "-");
        assert_eq!(&date[10..11], " ");
        assert_eq!(&date[13..14], ":");
        assert_eq!(&date[16..17], ":");
        assert!(date[..4].chars().all(|c| c.is_ascii_digit()));
        assert_eq!(&body[19..20], " ");
        assert_eq!(&body[20..21], "(");
        assert!(body.ends_with(')'));
    }
}
