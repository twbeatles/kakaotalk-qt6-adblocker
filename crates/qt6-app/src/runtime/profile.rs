//! 프로파일 로딩 (SRP: 프로파일 원천 결정만 담당).

use qt6_core::LayoutProfile;

/// 사용자 지정 프로파일 크기 상한. 실 프로파일은 수 KB이므로 1MB면 충분하고,
/// 거대 파일 오지정 시 메모리를 통째로 올리지 않는다 (SEC-002).
pub const MAX_PROFILE_BYTES: u64 = 1024 * 1024;

pub fn load_profile(path: Option<&std::path::Path>) -> Result<LayoutProfile, String> {
    // 로그인 자동 시작·바로가기·단독 EXE 실행의 작업 디렉터리는 저장소가 아니다.
    // 기본 프로파일은 빌드에 고정하고, 명시된 파일 오류는 대체 없이 보고한다.
    let text = match path {
        Some(path) => {
            let file =
                std::fs::File::open(path).map_err(|e| format!("profile read failed: {e}"))?;
            let metadata = file
                .metadata()
                .map_err(|e| format!("profile read failed: {e}"))?;
            if !metadata.is_file() {
                return Err("profile read failed: expected a regular file".into());
            }
            if metadata.len() > MAX_PROFILE_BYTES {
                return Err(format!("profile too large (limit {MAX_PROFILE_BYTES})"));
            }
            read_profile_text(file)?
        }
        None => include_str!("../../../../profiles/beta-26.9.2.447.json").to_string(),
    };
    LayoutProfile::parse_json(&text).map_err(|e| format!("profile invalid: {e}"))
}

fn read_profile_text(reader: impl std::io::Read) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    reader
        .take(MAX_PROFILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("profile read failed: {e}"))?;
    if bytes.len() as u64 > MAX_PROFILE_BYTES {
        return Err(format!("profile too large (limit {MAX_PROFILE_BYTES})"));
    }
    String::from_utf8(bytes).map_err(|e| format!("profile read failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_growth_is_bounded_after_metadata_was_checked() {
        let mut reader = std::io::repeat(b'x');
        let error = read_profile_text(&mut reader).unwrap_err();
        assert!(error.contains("too large"));
        assert!(read_profile_text(std::io::Cursor::new([0xff])).is_err());
    }

    #[test]
    fn oversized_profile_is_rejected_before_read() {
        let dir = std::env::temp_dir().join(format!("qt6adb-profile-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("huge.json");
        // 메타데이터만으로 거부되도록 실제 바이트는 적게 쓴다.
        std::fs::write(&path, b"{}").unwrap();
        assert!(load_profile(Some(&path)).is_err());
        // 크기를 속이기 위해 희소하게 늘린다.
        let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len(MAX_PROFILE_BYTES + 1).unwrap();
        drop(f);
        let err = load_profile(Some(&path)).unwrap_err();
        assert!(err.contains("too large"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundled_profile_loads() {
        let profile = load_profile(None).expect("bundled profile parses");
        assert_eq!(profile.profile_id, "kakaotalk-qt6-beta-26.9.2.447");
    }
}
