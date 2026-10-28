//! 타깃 검증: 이름·해시·서명·버전·프로세스 생성시각 복합 확인.
//!
//! 하나라도 불일치하면 `Unverified` → 호출자는 무조작(OBSERVE_ONLY)한다.

use qt6_core::LayoutProfile;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VerifyError {
    #[error("unverified build: {0}")]
    Unverified(String),
    #[error("observation failed: {0}")]
    Observation(String),
}

/// 검증된 타깃 핸들.
#[derive(Debug, Clone)]
pub struct VerifiedTarget {
    pub pid: u32,
    pub process_start: u64,
    pub exe_path: String,
    pub sha256_hex: String,
    pub product_version: String,
}

/// 프로세스 기본 정보 (플랫폼 추상화: Windows 실측 또는 호출자 제공).
#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub exe_path: String,
    pub process_start: u64,
}

/// 타깃 검증기.
#[derive(Debug, Clone)]
pub struct TargetVerifier {
    profile: LayoutProfile,
}

impl TargetVerifier {
    pub fn new(profile: LayoutProfile) -> Self {
        Self { profile }
    }

    pub fn profile(&self) -> &LayoutProfile {
        &self.profile
    }

    /// sha256(소문자 hex) + 실행파일명 + 서명 지문 + 프로세스 시작시각 일치 확인.
    pub fn verify(
        &self,
        info: &ProcessInfo,
        sha256_hex: &str,
        signer_thumbprint: Option<&str>,
        product_version: Option<&str>,
    ) -> Result<VerifiedTarget, VerifyError> {
        let file_name = info
            .exe_path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .trim();
        if !self.profile.matches_executable(file_name) {
            return Err(VerifyError::Unverified(format!(
                "executable name mismatch: {file_name}"
            )));
        }
        if !self.profile.matches_hash(sha256_hex) {
            return Err(VerifyError::Unverified(
                "sha256 mismatch: unapproved binary".to_string(),
            ));
        }
        match signer_thumbprint {
            Some(tp) if tp.eq_ignore_ascii_case(self.profile.binary.signer_thumbprint.trim()) => {}
            _ => {
                return Err(VerifyError::Unverified(
                    "signer thumbprint mismatch".to_string(),
                ));
            }
        }
        if let Some(ver) = product_version {
            if !ver
                .trim()
                .eq_ignore_ascii_case(self.profile.binary.product_version.trim())
            {
                return Err(VerifyError::Unverified(format!(
                    "product version drift: {ver}"
                )));
            }
        }
        if info.process_start == 0 {
            return Err(VerifyError::Observation(
                "process start time unknown".to_string(),
            ));
        }
        Ok(VerifiedTarget {
            pid: info.pid,
            process_start: info.process_start,
            exe_path: info.exe_path.clone(),
            sha256_hex: sha256_hex.to_uppercase(),
            product_version: product_version.unwrap_or("").to_string(),
        })
    }
}

/// 파일의 SHA-256을 소문자 hex로 계산한다.
pub fn sha256_file_hex(path: &str) -> Result<String, VerifyError> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).map_err(|e| VerifyError::Observation(e.to_string()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}
