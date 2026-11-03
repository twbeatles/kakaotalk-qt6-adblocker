//! 파일 해시 (SRP: 교체 전후 무결성 대조용 sha256만 담당).
//!
//! 백업 기록·교체 재확인이 같은 대조를 쓰므로 한 곳에 둔다.

use std::path::Path;

use sha2::{Digest, Sha256};

pub(crate) fn sha256_file(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}
