//! 타깃 검증 실패 경로 (실제 프로파일 + 실제 파일시스템).

use qt6_core::LayoutProfile;
use qt6_engine::verifier::sha256_file_hex;
use qt6_engine::{ProcessInfo, TargetVerifier};

const PROFILE_JSON: &str = include_str!("../../../profiles/beta-26.9.2.447.json");

fn verifier() -> TargetVerifier {
    let profile = LayoutProfile::parse_json(PROFILE_JSON).expect("profile parses");
    TargetVerifier::new(profile)
}

fn info_with_start(process_start: u64) -> ProcessInfo {
    ProcessInfo {
        pid: 5708,
        exe_path: "C:\\Apps\\Kakao\\KakaoTalkUI.exe".to_string(),
        process_start,
    }
}

const PINNED_SHA: &str = "3D9DC1F71D93920E872FBE4F4A0DB0028A9C8FF489C06F1F0EB837A83BB317C9";

#[test]
fn verify_rejects_zero_process_start() {
    // 생성시각을 모르면 핸들 재사용 펜스(I09)가 설 수 없으므로 관찰 실패다.
    let err = verifier()
        .verify(&info_with_start(0), PINNED_SHA, Some("Kakao Corp."), None)
        .unwrap_err();
    assert!(
        err.to_string().contains("start time"),
        "unexpected error: {err}"
    );
}

#[test]
fn verify_rejects_empty_executable_name() {
    let mut info = info_with_start(999);
    info.exe_path = String::new();
    let err = verifier()
        .verify(&info, PINNED_SHA, Some("Kakao Corp."), None)
        .unwrap_err();
    assert!(
        err.to_string().contains("executable name"),
        "unexpected error: {err}"
    );
}

#[test]
fn trusted_signer_is_accepted_without_hash_pin_or_version() {
    // D1: 버전 무관 서명자 신뢰 (동작 변경 없음, 테스트로 고정).
    // 호출자가 product_version을 생략하면(`verify_current_build` 경로)
    // 해시 핀이 깨진 자체 업데이트 빌드도 Kakao Corp. 서명으로 신뢰한다.
    let unpinned = "ab".repeat(32);
    let ok = verifier()
        .verify(&info_with_start(999), &unpinned, Some("Kakao Corp."), None)
        .expect("trusted signer without pin or version verifies");
    assert_eq!(ok.product_version, "");
}

#[test]
fn explicit_version_mismatch_is_still_rejected() {
    // product_version을 명시하면 버전 게이트가 그대로 동작한다.
    let unpinned = "ab".repeat(32);
    for sha in [unpinned.as_str(), PINNED_SHA] {
        let err = verifier()
            .verify(
                &info_with_start(999),
                sha,
                Some("Kakao Corp."),
                Some("99.99.99.999"),
            )
            .unwrap_err();
        assert!(
            err.to_string().contains("product version drift"),
            "unexpected error: {err}"
        );
    }
    // 핀이 맞고 버전이 일치하면 명시 버전도 통과한다.
    verifier()
        .verify(
            &info_with_start(999),
            PINNED_SHA,
            Some("Kakao Corp."),
            Some("26.9.2.447"),
        )
        .expect("pinned hash with matching version verifies");
}

#[test]
fn trusts_signer_ignores_case_and_surrounding_whitespace() {
    let profile = LayoutProfile::parse_json(PROFILE_JSON).expect("profile parses");
    assert!(profile.trusts_signer("Kakao Corp."));
    assert!(profile.trusts_signer("kakao corp."));
    assert!(profile.trusts_signer("  Kakao Corp.  "));
    assert!(!profile.trusts_signer("Kakao"));
    assert!(!profile.trusts_signer(""));
    assert!(!profile.trusts_signer("   "));
}

#[test]
fn sha256_of_missing_file_is_observation_error() {
    let missing = std::env::temp_dir().join(format!("qt6adb-no-such-file-{}", std::process::id()));
    let _ = std::fs::remove_file(&missing);
    let err = sha256_file_hex(missing.to_str().unwrap()).unwrap_err();
    assert!(
        err.to_string().contains("observation failed"),
        "unexpected error: {err}"
    );
}

#[test]
fn sha256_of_real_file_matches_manifest_hex() {
    // 같은 바이트는 항상 같은 소문자 hex다 (캐시·검증의 전제).
    let dir = std::env::temp_dir().join(format!("qt6adb-sha-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("probe.bin");
    std::fs::write(&path, b"abc").unwrap();
    assert_eq!(
        sha256_file_hex(path.to_str().unwrap()).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
