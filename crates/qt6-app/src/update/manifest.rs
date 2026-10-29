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
    ARTIFACT_FILE_NAME, MAX_ARTIFACT_BYTES, MAX_MANIFEST_BYTES, RELEASE_DOWNLOAD_PREFIX,
    UpdateManifest,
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
            // 서명이 유효해도 파싱 불가한 만료 시각은 거부한다 (fail-closed).
            // 만료 검증이 무력화되면 서명된 구 매니페스트의 재생 허용 기간이
            // 서명자 실수로 무한정 늘어난다.
            return Err(UpdateError::Message(
                "업데이트 매니페스트 만료 시각이 올바르지 않습니다 (UTC RFC3339 필요).".into(),
            ));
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
    // 엄격 UTC `Z` 형식만 허용한다 (`YYYY-MM-DDTHH:MM:SSZ`, 정확히 20자).
    // 타임존 오프셋을 무시하고 파싱하면 만료 시각이 최대 9시간 어긋나고,
    // 존재하지 않는 날짜가 다음 달로 흘러가 만료 판정을 왜곡한다.
    let s = s.trim();
    if s.len() != 20 || !s.ends_with('Z') {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let digits = |lo: usize, hi: usize| -> Option<u64> {
        if !b[lo..hi].iter().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s[lo..hi].parse().ok()
    };
    let year = digits(0, 4)?;
    let month = digits(5, 7)?;
    let day = digits(8, 10)?;
    let hour = digits(11, 13)?;
    let min = digits(14, 16)?;
    let sec = digits(17, 19)?;
    if !(1..=12).contains(&month) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let dim = days_in_month(year, month);
    if day == 0 || day > dim {
        return None;
    }
    let mut days = 0;
    for y in 1970..year {
        days += if is_leap_year(y) { 366 } else { 365 };
    }
    for m in 1..month {
        days += days_in_month(year, m);
    }
    days += day - 1;
    Some(days * 86400 + hour * 3600 + min * 60 + sec)
}

fn days_in_month(year: u64, month: u64) -> u64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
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
    fn expiry_timestamp_parsing_is_strict_utc() {
        assert!(parse_rfc3339_timestamp("2031-01-01T00:00:00Z").is_some());
        assert!(parse_rfc3339_timestamp("not-a-timestamp").is_none());
        assert!(parse_rfc3339_timestamp("2027-13-99T99:99:99Z").is_none());
        // 타임존 오프셋·접미사 없는 형식은 거부한다 (UTC 'Z'만 허용).
        assert!(parse_rfc3339_timestamp("2031-01-01T00:00:00+09:00").is_none());
        assert!(parse_rfc3339_timestamp("2031-01-01T00:00:00").is_none());
        // 존재하지 않는 날짜는 거부한다.
        assert!(parse_rfc3339_timestamp("2027-02-30T00:00:00Z").is_none());
        assert!(parse_rfc3339_timestamp("2027-04-31T00:00:00Z").is_none());
        assert!(parse_rfc3339_timestamp("2027-02-29T00:00:00Z").is_none());
        // 윤년 2월 29일은 허용한다.
        assert!(parse_rfc3339_timestamp("2028-02-29T00:00:00Z").is_some());
        // 구분자 변형은 거부한다.
        assert!(parse_rfc3339_timestamp("2031/01/01T00:00:00Z").is_none());
        assert!(parse_rfc3339_timestamp("2031-01-01 00:00:00Z").is_none());
    }

    fn signed_doc_with_expiry(expiry: Option<&str>, key: &SigningKey) -> Vec<u8> {
        use ed25519_dalek::Signer as _;
        let mut payload = serde_json::json!({
            "artifact_url": expected_artifact_url("v0.2.0"),
            "sha256": "a".repeat(64),
            "size": 1024,
            "tag": "v0.2.0",
            "version": "0.2.0",
        });
        if let Some(exp) = expiry {
            payload["expires_at"] = serde_json::json!(exp);
        }
        let canonical = canonical_payload_python(&payload).unwrap();
        let sig = key.sign(&canonical);
        serde_json::to_vec(&serde_json::json!({
            "payload": payload,
            "signature": base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()),
        }))
        .unwrap()
    }

    /// 릴리스 채널 무결성: 저장소에 커밋된 `update.json`이 임베드된
    /// 공개키로 검증되어야 한다. 서명·URL pin·버전 순서가 깨진 매니페스트의
    /// 커밋을 막는다.
    #[test]
    fn committed_update_json_verifies_against_embedded_key() {
        let document = include_bytes!("../../../../update.json");
        // 커밋된 매니페스트는 현재 버전보다 반드시 새로워야 한다.
        let manifest = parse_and_verify_manifest(document, "0.1.0").unwrap();
        assert_eq!(manifest.tag, format!("v{}", manifest.version));
        assert_eq!(manifest.artifact_url, expected_artifact_url(&manifest.tag));
        assert_eq!(manifest.sha256.len(), 64);
        assert!(manifest.size > 0 && manifest.size <= MAX_ARTIFACT_BYTES);
    }

    #[test]
    fn manifest_with_unparseable_expiry_is_rejected() {
        let signing = SigningKey::from_bytes(&[42u8; 32]);
        let public_b64 =
            base64::engine::general_purpose::STANDARD.encode(signing.verifying_key().to_bytes());
        // 파싱 불가한 만료 시각은 서명이 유효해도 거부된다 (fail-closed).
        let bad = signed_doc_with_expiry(Some("soon-ish"), &signing);
        assert!(parse_and_verify_manifest_with_key(&bad, "0.1.0", &public_b64).is_err());
        // 만료 시각이 없으면 기존처럼 통과한다 (update.json v0.1.0 호환).
        let none = signed_doc_with_expiry(None, &signing);
        assert!(parse_and_verify_manifest_with_key(&none, "0.1.0", &public_b64).is_ok());
        // 미래의 엄격 UTC 시각은 통과한다.
        let good = signed_doc_with_expiry(Some("2031-01-01T00:00:00Z"), &signing);
        assert!(parse_and_verify_manifest_with_key(&good, "0.1.0", &public_b64).is_ok());
        // 지난 시각은 만료로 거부된다.
        let past = signed_doc_with_expiry(Some("2000-01-01T00:00:00Z"), &signing);
        assert!(parse_and_verify_manifest_with_key(&past, "0.1.0", &public_b64).is_err());
    }
}
