//! 타깃 발견·빌드 검증 (SRP: "어떤 프로세스를 만질 것인가"만 담당).
//!
//! DIP: 명령 핸들러는 Win32 API가 아니라 이 모듈의 함수에 의존한다.

use qt6_core::LayoutProfile;

pub fn discover_target_pid() -> Option<u32> {
    #[cfg(windows)]
    {
        qt6_win32::find_pids_by_name("KakaoTalkUI.exe")
            .into_iter()
            .next()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 파일 해시 캐시 (경로·크기·mtime 키).
/// 해시는 파일 바이트의 순수 함수이므로 메타데이터 일치 시 재사용한다.
/// 서명 유효성은 시간 의존적일 수 있어 캐시하지 않는다.
#[cfg(windows)]
static HASH_CACHE: std::sync::Mutex<Option<(String, u64, std::time::SystemTime, String)>> =
    std::sync::Mutex::new(None);

#[cfg(windows)]
fn sha256_file_cached(exe_path: &str) -> Option<String> {
    let meta = std::fs::metadata(exe_path).ok()?;
    let len = meta.len();
    let modified = meta.modified().ok()?;
    if let Ok(guard) = HASH_CACHE.lock() {
        if let Some((path, cached_len, cached_modified, sha)) = guard.as_ref() {
            if path == exe_path && *cached_len == len && *cached_modified == modified {
                return Some(sha.clone());
            }
        }
    }
    let sha = qt6_engine::verifier::sha256_file_hex(exe_path).ok()?;
    if let Ok(mut guard) = HASH_CACHE.lock() {
        *guard = Some((exe_path.to_string(), len, modified, sha.clone()));
    }
    Some(sha)
}

/// 가벼운 변경 감지: 해시+이름만 확인하고 서명 검증은 생략한다.
///
/// 30초 드리프트 검사처럼 "바뀌었는가"만 물을 때 쓴다. 시작·재시작·명시적
/// 적용에는 반드시 전체 검증(`verify_current_build`)을 쓴다: 서명 유효성은
/// 시간 의존적일 수 있어 생략·캐시 대상이 아니다. 불일치 의심 시 호출자는
/// 전체 검증으로 확정한다 (fail-closed 유지).
#[cfg(windows)]
pub fn quick_verify_build(profile: &LayoutProfile, pid: u32) -> bool {
    let Some(exe_path) = qt6_win32::image_path_of_pid(pid) else {
        return false;
    };
    let Some(sha) = sha256_file_cached(&exe_path) else {
        return false;
    };
    let file_name = exe_path.rsplit(['\\', '/']).next().unwrap_or("");
    profile.matches_hash(&sha) && profile.matches_executable(file_name)
}

#[cfg(windows)]
pub fn verify_current_build(profile: &LayoutProfile, pid: u32) -> bool {
    use qt6_engine::{ProcessInfo, TargetVerifier};
    // qt6-win32 프로세스 헬퍼 재사용 (참조 저장소 process.rs 이식분).
    let (exe_path, start) = match (
        qt6_win32::image_path_of_pid(pid),
        qt6_win32::process_start_time(pid),
    ) {
        (Some(p), Some(s)) => (p, s),
        _ => return false,
    };
    // 해시는 캐시 적중 시 파일 재읽기 없이 재사용한다 (동일 바이트=동일 해시).
    let sha = sha256_file_cached(&exe_path).unwrap_or_default();
    // Authenticode 내장 서명의 OS 신뢰 체인 검증 (지문 대조 아님).
    let signature_valid = qt6_win32::embedded_signature_is_valid(&exe_path);
    let verifier = TargetVerifier::new(profile.clone());
    verifier
        .verify(
            &ProcessInfo {
                pid,
                exe_path,
                process_start: start,
            },
            &sha,
            signature_valid,
            None, // 버전 검사는 생략: 해시 핀이 동일 바이너리를 고정한다
        )
        .is_ok()
}

/// 실행 중 타깃의 빌드 검증 상세 (서명·해시 상태).
/// 전체 경로는 출력하지 않는다 (사용자명 등 PII 차단): 파일명과
/// 불리언 판정만 보고한다.
#[cfg(windows)]
pub fn inspect_build(profile: &LayoutProfile, pid: u32) -> serde_json::Value {
    use qt6_engine::verifier::sha256_file_hex;
    let exe_path = qt6_win32::image_path_of_pid(pid).unwrap_or_default();
    let file_name = exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_string();
    let sha = if exe_path.is_empty() {
        String::new()
    } else {
        sha256_file_hex(&exe_path).unwrap_or_default()
    };
    let signature_valid = !exe_path.is_empty() && qt6_win32::embedded_signature_is_valid(&exe_path);
    serde_json::json!({
        "exe_file_name": file_name,
        "hash_match": !sha.is_empty() && profile.matches_hash(&sha),
        "signature_valid": signature_valid,
        "verified": !sha.is_empty()
            && profile.matches_hash(&sha)
            && signature_valid
            && profile.matches_executable(&file_name),
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn profile() -> LayoutProfile {
        LayoutProfile::parse_json(include_str!("../../../../profiles/beta-26.9.2.447.json"))
            .expect("bundled profile parses")
    }

    #[test]
    fn quick_verify_rejects_dead_pid() {
        // 존재하지 않는 pid는 변경 감지 실패(false)다.
        assert!(!quick_verify_build(&profile(), 0));
    }

    #[test]
    fn cached_hash_tracks_content_changes() {
        let dir = std::env::temp_dir().join(format!("qt6adb-hashcache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("probe.bin");
        std::fs::write(&file, b"abc").unwrap();
        let path = file.to_str().unwrap().to_string();
        let first = sha256_file_cached(&path).expect("hashes");
        // 같은 바이트는 캐시 적중으로 동일값을 돌려준다.
        assert_eq!(sha256_file_cached(&path).expect("hashes"), first);
        // 크기가 바뀌면 캐시가 무효화되어 다시 계산한다.
        std::fs::write(&file, b"abcd").unwrap();
        let second = sha256_file_cached(&path).expect("hashes");
        assert_ne!(first, second);
        assert_eq!(
            second,
            qt6_engine::verifier::sha256_file_hex(&path).unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
