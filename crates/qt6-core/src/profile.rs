//! 버전 기반 프로파일 파싱 (`profiles/*.json`).
//!
//! 새 해시/빌드는 자동 적용하지 않고 먼저 shadow 로 진입한다 (fail-closed).

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("invalid schema_version {0}: expected 1")]
    SchemaVersion(i64),
    #[error("invalid sha256: must be 64 hex chars")]
    Sha256,
    #[error("invalid bottom_banner rule: {0}")]
    Rule(&'static str),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutProfile {
    pub schema_version: i64,
    pub profile_id: String,
    pub channel: String,
    pub binary: BinaryIdentity,
    pub rules: SurfaceRules,
    #[serde(default)]
    pub allow_mutation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinaryIdentity {
    pub executable_name: String,
    pub product_version: String,
    pub sha256: String,
    /// 예약·문서용 서명자 지문. 판정에는 사용하지 않는다 — 서명 신뢰는
    /// OS 신뢰 체인 유효성(`embedded_signature_is_valid`)으로 확인한다.
    /// 스키마 호환을 위해 필드는 유지한다.
    pub signer_thumbprint: String,
    /// 신뢰하는 Authenticode 서명자 표시 이름 (예: `Kakao Corp`).
    ///
    /// 설정되면 해시 핀이 맞지 않아도 OS 신뢰 체인이 유효하고 리프 인증서
    /// 서명자 이름이 정확히 일치하는 빌드를 신뢰한다. 카카오톡 자체 업데이트
    /// 뒤에도 차단이 이어지게 하기 위함이다. 레이아웃 변경의 안전성은 헬퍼의
    /// QML 구조·지오메트리 검증이 별도로 지킨다 (불일치 시 변경 없이 거부).
    #[serde(default)]
    pub trusted_signer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfaceRules {
    pub bottom_banner: BottomBannerRule,
    #[serde(default)]
    pub rich_popup: Option<RichPopupRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BottomBannerRule {
    pub strategy: String,
    pub target_class_pattern: String,
    pub owner_class_pattern: String,
    pub owner_title: String,
    pub window_title: String,
    pub required_ex_style_mask: u32,
    pub expected_height_range: (i32, i32),
    pub child_ad_token: String,
    pub action: String,
}

impl BottomBannerRule {
    pub fn validate(&self) -> Result<(), ProfileError> {
        if self.strategy != "hide_owned_popup" || self.action != "ShowWindowHide" {
            return Err(ProfileError::Rule(
                "supported strategy/action: hide_owned_popup/ShowWindowHide",
            ));
        }
        if self.child_ad_token.trim().is_empty() {
            return Err(ProfileError::Rule("child_ad_token must not be empty"));
        }
        let (minimum, maximum) = self.expected_height_range;
        if minimum <= 0 || maximum < minimum {
            return Err(ProfileError::Rule(
                "expected_height_range must be positive and ordered",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RichPopupRule {
    #[serde(default = "default_observe_strategy")]
    pub strategy: String,
    #[serde(default = "default_none_action")]
    pub action: String,
}

fn default_observe_strategy() -> String {
    "observe_only".to_string()
}

fn default_none_action() -> String {
    "None".to_string()
}

/// `^...$` 앵커와 `.*` 와일드카드만 지원하는 최소 패턴 매치
/// (정규식 의존성 없이 프로파일의 `^Qt6.*QWindowIcon$` 형태를 해석).
pub fn pattern_matches(pattern: &str, text: &str) -> bool {
    let mut pat = pattern;
    let anchored_start = pat.starts_with('^');
    if anchored_start {
        pat = &pat[1..];
    }
    let anchored_end = pat.ends_with('$');
    if anchored_end {
        pat = &pat[..pat.len() - 1];
    }
    let parts: Vec<&str> = pat.split(".*").collect();
    if parts.len() == 1 {
        return match (anchored_start, anchored_end) {
            (true, true) => text == pat,
            (true, false) => text.starts_with(pat),
            (false, true) => text.ends_with(pat),
            (false, false) => text.contains(pat),
        };
    }
    let mut rest = text;
    for (index, part) in parts.iter().enumerate() {
        if index == 0 && anchored_start {
            let Some(tail) = rest.strip_prefix(part) else {
                return false;
            };
            rest = tail;
        } else if index == parts.len() - 1 && anchored_end {
            // A wildcard precedes the last part: match the final occurrence.
            // An empty last part is a trailing wildcard and accepts any tail.
            return rest.ends_with(part);
        } else if let Some(position) = rest.find(part) {
            rest = &rest[position + part.len()..];
        } else {
            return false;
        }
    }
    true
}

impl LayoutProfile {
    pub fn parse_json(text: &str) -> Result<Self, ProfileError> {
        let profile: Self = serde_json::from_str(text)?;
        profile.validate()?;
        Ok(profile)
    }

    pub fn validate(&self) -> Result<(), ProfileError> {
        if self.schema_version != 1 {
            return Err(ProfileError::SchemaVersion(self.schema_version));
        }
        let sha = self.binary.sha256.trim();
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(ProfileError::Sha256);
        }
        self.rules.bottom_banner.validate()
    }

    /// 실행 파일명이 프로파일 대상과 일치하는지 (대소문자 무시).
    pub fn matches_executable(&self, file_name: &str) -> bool {
        self.binary
            .executable_name
            .eq_ignore_ascii_case(file_name.trim())
    }

    /// 서명자 이름이 프로파일의 신뢰 서명자와 정확히 일치하는지 (대소문자 무시).
    /// `trusted_signer`가 없거나 비어 있으면 언제나 거짓이다.
    pub fn trusts_signer(&self, signer: &str) -> bool {
        self.binary
            .trusted_signer
            .as_deref()
            .map(str::trim)
            .is_some_and(|want| !want.is_empty() && want.eq_ignore_ascii_case(signer.trim()))
    }

    /// 디스크 해시가 프로파일과 일치하는지 (대소문자 무시).
    pub fn matches_hash(&self, sha256_hex: &str) -> bool {
        self.binary.sha256.eq_ignore_ascii_case(sha256_hex.trim())
    }
}
