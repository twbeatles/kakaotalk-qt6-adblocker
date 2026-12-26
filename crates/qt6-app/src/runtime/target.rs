//! 타깃 발견·빌드 검증 (SRP: "어떤 프로세스를 만질 것인가"만 담당).
//!
//! DIP: 명령 핸들러는 Win32 API가 아니라 이 모듈의 함수에 의존한다.

use qt6_core::LayoutProfile;

/// 관리 대상 후보. 조회하지 못한 값은 `None`이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetCandidate {
    pub pid: u32,
    pub session: Option<u32>,
    pub start: Option<u64>,
}

/// 현재 로그인 세션의 후보만 우선순위대로 고른다 (순수 함수, ISSUE-035).
///
/// 다른 사용자의 카카오톡은 검증도 변경도 할 수 없으므로 대상이 아니다.
/// 시작시각을 읽을 수 있는 후보가 먼저이고, 그 안에서는 PID 순서다.
/// 현재 세션을 알 수 없을 때만 세션을 가리지 않는다.
pub fn rank_session_targets(
    mut candidates: Vec<TargetCandidate>,
    current_session: Option<u32>,
) -> Vec<u32> {
    candidates.retain(|c| current_session.is_none() || c.session == current_session);
    candidates.sort_by_key(|c| (c.start.is_none(), c.pid));
    candidates.into_iter().map(|c| c.pid).collect()
}

/// 현재 로그인 세션에서 실행 중인 카카오톡 PID (관리 우선순위 순).
///
/// 생존 판정에는 쓰지 않는다: 그쪽은 모든 세션을 보는 `try_process_ids`다.
#[cfg(windows)]
pub fn session_target_pids() -> Vec<u32> {
    let candidates = qt6_win32::find_pids_by_name(qt6_win32::KAKAO_QT6_EXE)
        .into_iter()
        .map(|pid| TargetCandidate {
            pid,
            session: qt6_win32::session_id_of_pid(pid),
            start: qt6_win32::process_start_time(pid),
        })
        .collect();
    rank_session_targets(candidates, qt6_win32::session_id_of_pid(std::process::id()))
}

pub fn discover_target_pid() -> Option<u32> {
    #[cfg(windows)]
    {
        session_target_pids().into_iter().next()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 파일 해시 캐시 (경로·크기·mtime 키).
/// 해시는 파일 바이트의 순수 함수이므로 메타데이터 일치 시 재사용한다.
/// 서명 유효성은 시간 의존적일 수 있어 캐시하지 않는다.
/// 검증 실패 시 기록용 관측 식별자. 경로 전체는 남기지 않는다
/// (사용자명 등 PII 차단): 파일명·해시·서명자만으로 프로파일 판정에 충분하다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedBuild {
    pub exe_name: String,
    pub sha256: String,
    pub signer: Option<String>,
}

/// 실행 중 프로세스의 빌드 식별자를 관측한다. 검증 판정과 무관하게,
/// 미검증 빌드의 지문(새 카카오톡 릴리스의 핀 후보)을 남기기 위해 쓴다.
#[cfg(windows)]
pub fn observe_build(pid: u32) -> Option<ObservedBuild> {
    let exe_path = qt6_win32::image_path_of_pid(pid)?;
    let exe_name = exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_string();
    if exe_name.is_empty() {
        return None;
    }
    let sha256 = sha256_file_cached(&exe_path)?;
    let signer = qt6_win32::embedded_signature_signer(&exe_path);
    Some(ObservedBuild {
        exe_name,
        sha256,
        signer,
    })
}

/// 로그용 한 줄 요약 (민감정보 없음: 해시·서명자·파일명만).
#[cfg(windows)]
pub fn describe_observed(observed: &ObservedBuild) -> String {
    format!(
        "exe={} sha256={} signer={}",
        observed.exe_name,
        observed.sha256,
        observed.signer.as_deref().unwrap_or("none"),
    )
}

#[cfg(windows)]
static HASH_CACHE: std::sync::Mutex<Option<(String, u64, std::time::SystemTime, String)>> =
    std::sync::Mutex::new(None);

#[cfg(windows)]
fn sha256_file_cached(exe_path: &str) -> Option<String> {
    let meta = std::fs::metadata(exe_path).ok()?;
    let len = meta.len();
    let modified = meta.modified().ok()?;
    if let Ok(guard) = HASH_CACHE.lock()
        && let Some((path, cached_len, cached_modified, sha)) = guard.as_ref()
        && path == exe_path
        && *cached_len == len
        && *cached_modified == modified
    {
        return Some(sha.clone());
    }
    let sha = qt6_engine::verifier::sha256_file_hex(exe_path).ok()?;
    if let Ok(mut guard) = HASH_CACHE.lock() {
        *guard = Some((exe_path.to_string(), len, modified, sha.clone()));
    }
    Some(sha)
}

/// 마지막으로 전체 검증(서명자 포함)을 통과한 실행 파일 해시.
///
/// 해시 핀이 없는 자체 업데이트 빌드도 30초 드리프트 검사를 가볍게
/// 통과시키기 위한 것이다. 같은 바이트면 같은 서명이므로 재사용해도
/// 판정이 바뀌지 않는다 (바뀌면 해시가 달라져 전체 검증으로 간다).
#[cfg(windows)]
static LAST_VERIFIED_SHA: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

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
    let known = profile.matches_hash(&sha)
        || LAST_VERIFIED_SHA
            .lock()
            .ok()
            .is_some_and(|g| g.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(&sha)));
    known && profile.matches_executable(file_name)
}

#[cfg(windows)]
pub fn verify_current_build(profile: &LayoutProfile, pid: u32) -> bool {
    let Some(observed) = observe_target_for_verify(pid) else {
        return false;
    };
    verify_observed_build(profile, pid, &observed)
}

/// 검증에 쓸 1회 관측 스냅샷 (verify-then-act 단일화, ISSUE-029).
///
/// 검증과 적용이 같은 세대를 보게 한 번의 조회로 모은다. 경로·시각 조회
/// 실패에만 `None`으로 fail-closed하고, 해시 읽기 실패는 기존대로 빈 값으로
/// 두어 서명 신뢰 판정을 그대로 따른다 (동작 변경 없음).
#[cfg(windows)]
pub struct ObservedTarget {
    pub exe_path: String,
    pub sha256: String,
    pub signer: Option<String>,
    pub process_start: u64,
}

/// 검증용 관측을 한 번에 수행한다. `None`이면 검증 불가(거부)다.
#[cfg(windows)]
pub fn observe_target_for_verify(pid: u32) -> Option<ObservedTarget> {
    // qt6-win32 프로세스 헬퍼 재사용 (참조 저장소 process.rs 이식분).
    let (exe_path, process_start) = match (
        qt6_win32::image_path_of_pid(pid),
        qt6_win32::process_start_time(pid),
    ) {
        (Some(p), Some(s)) => (p, s),
        _ => return None,
    };
    // 해시는 캐시 적중 시 파일 재읽기 없이 재사용한다 (동일 바이트=동일 해시).
    let sha256 = sha256_file_cached(&exe_path).unwrap_or_default();
    // Authenticode 내장 서명의 OS 신뢰 체인 검증 + 리프 서명자 이름.
    let signer = qt6_win32::embedded_signature_signer(&exe_path);
    Some(ObservedTarget {
        exe_path,
        sha256,
        signer,
        process_start,
    })
}

/// 관측 스냅샷으로 검증한다. 호출자는 같은 스냅샷의 `process_start`를
/// 적용에도 공유해야 한다 (검증 시점과 다른 세대 사용 금지).
#[cfg(windows)]
pub fn verify_observed_build(profile: &LayoutProfile, pid: u32, observed: &ObservedTarget) -> bool {
    use qt6_engine::{ProcessInfo, TargetVerifier};
    let verifier = TargetVerifier::new(profile.clone());
    let ok = verifier
        .verify(
            &ProcessInfo {
                pid,
                exe_path: observed.exe_path.clone(),
                process_start: observed.process_start,
            },
            &observed.sha256,
            observed.signer.as_deref(),
            None, // 버전 검사는 생략: 해시 핀 또는 신뢰 서명자가 판정한다
        )
        .is_ok();
    if ok && let Ok(mut guard) = LAST_VERIFIED_SHA.lock() {
        *guard = Some(observed.sha256.clone());
    }
    ok
}

/// 레이아웃 헬퍼에 넘길 이미지 핀. 전체 검증을 먼저 통과해야 하며, 통과한
/// 실행 파일과 같은 폴더의 Qt DLL 4개를 해시한다. DLL이 없으면 실패한다.
#[cfg(windows)]
pub fn reflow_image_pins(
    profile: &LayoutProfile,
    pid: u32,
) -> Result<qt6_app::reflow::ImagePins, String> {
    use qt6_engine::verifier::sha256_file_hex;
    if !verify_current_build(profile, pid) {
        return Err("카카오톡 빌드 검증 실패 (서명·해시)".to_string());
    }
    let exe_path =
        qt6_win32::image_path_of_pid(pid).ok_or_else(|| "카카오톡 경로 확인 실패".to_string())?;
    let exe = sha256_file_cached(&exe_path).ok_or_else(|| "카카오톡 해시 실패".to_string())?;
    let dir = std::path::Path::new(&exe_path)
        .parent()
        .ok_or_else(|| "카카오톡 폴더 확인 실패".to_string())?;
    let hash = |name: &str| {
        let path = dir.join(name);
        sha256_file_hex(&path.to_string_lossy()).map_err(|_| format!("{name} 해시 실패"))
    };
    Ok(qt6_app::reflow::ImagePins {
        exe,
        qt: [
            hash("Qt6Core.dll")?,
            hash("Qt6Gui.dll")?,
            hash("Qt6Qml.dll")?,
            hash("Qt6Quick.dll")?,
        ],
    })
}

/// 실행 중 타깃의 빌드 검증 상세 (서명·해시 상태).
/// 전체 경로는 출력하지 않는다 (사용자명 등 PII 차단): 파일명과
/// 불리언 판정만 보고한다. 서명자 이름은 공개 인증서 정보라 포함한다.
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
    let signer = if exe_path.is_empty() {
        None
    } else {
        qt6_win32::embedded_signature_signer(&exe_path)
    };
    let hash_match = !sha.is_empty() && profile.matches_hash(&sha);
    let signer_trusted = signer.as_deref().is_some_and(|s| profile.trusts_signer(s));
    serde_json::json!({
        "exe_file_name": file_name,
        // 관측 해시 자체: 새 릴리스의 프로파일 핀 후보 (`docs/PROFILE_UPDATE.md`).
        // 공인 바이너리 해시라 PII가 아니다.
        "observed_sha256": sha,
        "hash_match": hash_match,
        "signature_valid": signer.is_some(),
        "signer": signer,
        "signer_trusted": signer_trusted,
        "verified": !sha.is_empty()
            && signer.is_some()
            && (hash_match || signer_trusted)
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
    fn full_verify_rejects_dead_pid() {
        // self-check의 `verified`가 쓰는 전체 검증도 fail-closed다 (ISSUE-024).
        assert!(!verify_current_build(&profile(), 0));
    }

    #[test]
    fn observe_returns_none_for_dead_pid() {
        // 관측 불가면 검증 불가다 (스냅샷 단일화의 fail-closed 진입점).
        assert!(observe_target_for_verify(0).is_none());
    }

    #[test]
    fn observed_snapshot_matches_fresh_queries() {
        // 스냅샷은 같은 순간의 조회를 묶는다: 검증과 적용이 같은 세대를
        // 보게 한다 (ISSUE-029).
        let pid = std::process::id();
        let observed = observe_target_for_verify(pid).expect("self observable");
        assert_eq!(
            observed.process_start,
            qt6_win32::process_start_time(pid).expect("self start known")
        );
        assert_eq!(
            observed.exe_path,
            qt6_win32::image_path_of_pid(pid).expect("self path known")
        );
        assert!(!observed.exe_path.is_empty());
    }

    #[test]
    fn observed_verify_rejects_zero_start() {
        // 시작시각 0 스냅샷은 서명자·해시와 무관하게 거부된다 (게이트와
        // 같은 fail-closed; `TargetVerifier::verify`의 시작시각 거부와 대칭).
        let pid = std::process::id();
        let observed = observe_target_for_verify(pid).expect("self observable");
        let zeroed = ObservedTarget {
            process_start: 0,
            ..observed
        };
        assert!(!verify_observed_build(&profile(), pid, &zeroed));
    }

    #[test]
    fn observe_build_reports_self_without_paths() {
        // 보안: 전체 경로는 절대 포함하지 않는다 (사용자명 등 PII 차단).
        let observed = observe_build(std::process::id()).expect("self observable");
        assert!(!observed.exe_name.is_empty());
        assert!(!observed.exe_name.contains(['\\', '/']));
        assert_eq!(observed.sha256.len(), 64);
        assert!(observed.sha256.chars().all(|c| c.is_ascii_hexdigit()));
        let line = describe_observed(&observed);
        assert!(line.contains(&observed.exe_name));
        assert!(line.contains(&observed.sha256));
    }

    fn candidate(pid: u32, session: Option<u32>, start: Option<u64>) -> TargetCandidate {
        TargetCandidate {
            pid,
            session,
            start,
        }
    }

    /// 입력 조건: 다른 세션의 PID가 더 작다. 기대 결과: 현재 세션의
    /// 카카오톡만 고르고, 없으면 대상이 없다 (ISSUE-035).
    #[test]
    fn target_selection_stays_in_the_current_session() {
        let both = vec![
            candidate(100, Some(1), Some(5)),
            candidate(900, Some(2), Some(6)),
        ];
        assert_eq!(rank_session_targets(both.clone(), Some(2)), [900]);
        assert_eq!(rank_session_targets(both.clone(), Some(1)), [100]);
        assert!(rank_session_targets(both.clone(), Some(3)).is_empty());
        // 세션을 읽지 못한 후보는 다른 사용자의 것으로 본다.
        assert!(rank_session_targets(vec![candidate(7, None, None)], Some(2)).is_empty());
        // 현재 세션을 모르면 기존처럼 PID 순서로 고른다.
        assert_eq!(rank_session_targets(both, None), [100, 900]);
    }

    #[test]
    fn target_selection_prefers_an_identifiable_process() {
        let same = vec![
            candidate(100, Some(2), None),
            candidate(300, Some(2), Some(6)),
            candidate(200, Some(2), Some(9)),
        ];
        assert_eq!(rank_session_targets(same, Some(2)), [200, 300, 100]);
    }

    #[test]
    fn own_session_is_known() {
        assert!(qt6_win32::session_id_of_pid(std::process::id()).is_some());
        assert_eq!(qt6_win32::session_id_of_pid(u32::MAX - 3), None);
    }

    #[test]
    fn observe_build_rejects_dead_pid() {
        assert!(observe_build(0).is_none());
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
