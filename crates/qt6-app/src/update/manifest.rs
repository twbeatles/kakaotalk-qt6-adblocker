//! 서명 매니페스트 파싱·검증 (참조 `updater/manifest.rs` 이식).
//!
//! 변경점: 아티팩트 URL을 독립 채널(`kakaotalk-qt6-adblocker`)로 고정,
//! 레거시 접두사 허용 제거, 독립 바이너리명으로 검증.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde_json::Value;

use super::canonical::canonical_payload_python;
use super::error::UpdateError;
use super::model::{
    UpdateManifest, ARTIFACT_FILE_NAME, MAX_ARTIFACT_BYTES, MAX_MANIFEST_BYTES,
    RELEASE_DOWNLOAD_PREFIX,
};
use super::version::is_newer;
use crate::config::UPDATE_PUBLIC_KEY_B64;

pub fn expected_artifact_url(tag: &str) -> String {
    format!("{RELEASE_DOWNLOAD_PREFIX}{tag}/{ARTIFACT_FILE_NAME}")
}

pub fn is_valid_artifact_url(artifact_url: &str, tag: &str) -> bool {
    if !artifact_url.starts_with("https://") {
        return false;
    }
    artifact_url == expected_artifact_url(tag)
}

pub fn parse_and_verify_manifest(
    document: &[u8],
    current_version: &str,
) -> Result<UpdateManifest, UpdateError> {
    parse_and_verify_manifest_with_key(document, current_version, UPDATE_PUBLIC_KEY_B64)
}

fn parse_and_verify_manifest_with_key(
    document: &[u8],
    current_version: &str,
    public_key_b64: &str,
) -> Result<UpdateManifest, UpdateError> {
    if document.len() > MAX_MANIFEST_BYTES {
        return Err(UpdateError::Message(
            "업데이트 매니페스트가 올바르지 않습니다.".into(),
        ));
    }
    if public_key_b64.is_empty() {
        return Err(UpdateError::Message(
            "업데이트 채널이 설정되지 않았습니다 (서명키 미발급).".into(),
        ));
    }
    let parsed: Value = serde_json::from_slice(document)
        .map_err(|_| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?;
    let payload = parsed.get("payload").cloned().ok_or_else(|| {
        UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into())
    })?;
    let signature_b64 = parsed
        .get("signature")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into())
        })?;
    let signature = base64::engine::general_purpose::STANDARD
        .decode(signature_b64)
        .map_err(|_| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?;
    let public = base64::engine::general_purpose::STANDARD
        .decode(public_key_b64)
        .map_err(|_| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?;
    let key_bytes: [u8; 32] = public
        .as_slice()
        .try_into()
        .map_err(|_| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?;
    let key = VerifyingKey::from_bytes(&key_bytes)
        .map_err(|_| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?;
    let sig_bytes: [u8; 64] = signature
        .as_slice()
        .try_into()
        .map_err(|_| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?;
    let sig = Signature::from_bytes(&sig_bytes);
    let canonical = canonical_payload_python(&payload)?;
    key.verify(&canonical, &sig)
        .map_err(|_| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?;

    let version = payload
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?
        .to_string();
    let tag = payload
        .get("tag")
        .and_then(Value::as_str)
        .ok_or_else(|| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?
        .to_string();
    let artifact_url = payload
        .get("artifact_url")
        .and_then(Value::as_str)
        .ok_or_else(|| UpdateError::Message("업데이트 서명 또는 형식 검증에 실패했습니다.".into()))?
        .to_string();
    let sha256 = payload
        .get("sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| UpdateError::Message("업데이트 파일 정보가 올바르지 않습니다.".into()))?
        .to_lowercase();
    let size = payload
        .get("size")
        .and_then(Value::as_u64)
        .ok_or_else(|| UpdateError::Message("업데이트 파일 정보가 올바르지 않습니다.".into()))?;
    if !tag.starts_with('v') || tag[1..] != version {
        return Err(UpdateError::Message(
            "업데이트 태그 정보가 올바르지 않습니다.".into(),
        ));
    }
    if !is_valid_artifact_url(&artifact_url, &tag) {
        return Err(UpdateError::Message(
            "업데이트 파일 위치가 올바르지 않습니다.".into(),
        ));
    }
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(UpdateError::Message(
            "업데이트 파일 정보가 올바르지 않습니다.".into(),
        ));
    }
    if size == 0 || size > MAX_ARTIFACT_BYTES {
        return Err(UpdateError::Message(
            "업데이트 파일 크기가 허용 범위를 벗어났습니다.".into(),
        ));
    }
    if let Some(expires_at_str) = payload.get("expires_at").and_then(Value::as_str) {
        if let Some(exp_ts) = parse_rfc3339_timestamp(expires_at_str) {
            let now_ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if exp_ts <= now_ts {
                return Err(UpdateError::Message(
                    "업데이트 매니페스트가 만료되었습니다.".into(),
                ));
            }
        } else {
            // 서명은 유효하므로 fail-open, 빌더 변경 신호로 경고만 남긴다.
            eprintln!("warning: update manifest expires_at is not RFC3339");
        }
    }
    if !is_newer(&version, current_version)? {
        return Err(UpdateError::NoUpdate);
    }
    Ok(UpdateManifest {
        version,
        tag,
        artifact_url,
        sha256,
        size,
    })
}

fn parse_rfc3339_timestamp(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let year: u64 = s[0..4].parse().ok()?;
    let month: u64 = s[5..7].parse().ok()?;
    let day: u64 = s[8..10].parse().ok()?;
    let hour: u64 = s[11..13].parse().ok()?;
    let min: u64 = s[14..16].parse().ok()?;
    let sec: u64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let mut days = 0;
    for y in 1970..year {
        days += if is_leap_year(y) { 366 } else { 365 };
    }
    let days_in_months = if is_leap_year(year) {
        [0, 31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };
    for m in 1..month {
        days += days_in_months[m as usize];
    }
    days += day - 1;
    Some(days * 86400 + hour * 3600 + min * 60 + sec)
}

fn is_leap_year(y: u64) -> bool {
    (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    #[test]
    fn artifact_url_is_pinned_to_independent_channel() {
        assert_eq!(
            expected_artifact_url("v0.2.0"),
            "https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases/download/v0.2.0/kakaotalk-qt6-adblocker.exe"
        );
        assert!(is_valid_artifact_url(
            "https://github.com/twbeatles/kakaotalk-qt6-adblocker/releases/download/v0.2.0/kakaotalk-qt6-adblocker.exe",
            "v0.2.0"
        ));
        // 구 저장소·외부 호스트는 거부된다.
        assert!(!is_valid_artifact_url(
            "https://github.com/twbeatles/kakaotalk-layout-adblocker/releases/download/v0.2.0/kakaotalk-qt6-adblocker.exe",
            "v0.2.0"
        ));
        assert!(!is_valid_artifact_url(
            "https://malicious.example.com/kakaotalk-qt6-adblocker.exe",
            "v0.2.0"
        ));
    }

    #[test]
    fn unconfigured_channel_is_fail_closed() {
        let err = parse_and_verify_manifest(b"{}", "0.0.1").unwrap_err();
        assert!(matches!(err, UpdateError::Message(_)));
    }

    #[test]
    fn verifies_signed_manifest_and_rejects_forgery() {
        use ed25519_dalek::Signer as _;
        // 고정 테스트 키 (프로덕션 키 아님).
        let signing = SigningKey::from_bytes(&[42u8; 32]);
        let public_b64 =
            base64::engine::general_purpose::STANDARD.encode(signing.verifying_key().to_bytes());

        let payload = serde_json::json!({
            "artifact_url": expected_artifact_url("v0.2.0"),
            "expires_at": "2031-01-01T00:00:00Z",
            "sha256": "a".repeat(64),
            "size": 1024,
            "tag": "v0.2.0",
            "version": "0.2.0",
        });
        let canonical = canonical_payload_python(&payload).unwrap();
        let sig = signing.sign(&canonical);
        let doc = serde_json::to_vec(&serde_json::json!({
            "payload": payload,
            "signature": base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()),
        }))
        .unwrap();

        let manifest = parse_and_verify_manifest_with_key(&doc, "0.1.0", &public_b64).unwrap();
        assert_eq!(manifest.version, "0.2.0");
        // 동일 버전이면 NoUpdate.
        assert!(matches!(
            parse_and_verify_manifest_with_key(&doc, "0.2.0", &public_b64).unwrap_err(),
            UpdateError::NoUpdate
        ));

        // 위조 페이로드(서명 불일치)는 거부.
        let forged = serde_json::to_vec(&serde_json::json!({
            "payload": serde_json::json!({
                "artifact_url": "https://malicious.example.com/kakaotalk-qt6-adblocker.exe",
                "expires_at": "2031-01-01T00:00:00Z",
                "sha256": "a".repeat(64),
                "size": 1024,
                "tag": "v0.2.0",
                "version": "0.2.0",
            }),
            "signature": base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()),
        }))
        .unwrap();
        assert!(parse_and_verify_manifest_with_key(&forged, "0.1.0", &public_b64).is_err());
    }

    #[test]
    fn expiry_timestamp_parsing_documents_fail_open() {
        assert!(parse_rfc3339_timestamp("2031-01-01T00:00:00Z").is_some());
        assert!(parse_rfc3339_timestamp("not-a-timestamp").is_none());
        assert!(parse_rfc3339_timestamp("2027-13-99T99:99:99Z").is_none());
    }
}
