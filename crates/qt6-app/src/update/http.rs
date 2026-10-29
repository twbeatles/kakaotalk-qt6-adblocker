//! 매니페스트·아티팩트 다운로드+검증 (참조 `updater/http.rs` 이식).
//!
//! 변경점: 채널 상수만 독립값. 재시도 정책·크기 상한은 동일.

use std::io::Read;

use sha2::{Digest, Sha256};

use super::error::UpdateError;
use super::manifest::parse_and_verify_manifest;
use super::model::{
    HTTP_CONNECT_TIMEOUT, HTTP_READ_TIMEOUT, HTTP_TOTAL_TIMEOUT, MANIFEST_URL, MAX_MANIFEST_BYTES,
    USER_AGENT, UpdateManifest,
};
use crate::config::VERSION;

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn http_agent() -> ureq::Agent {
    let config = ureq::config::Config::builder()
        .timeout_connect(Some(HTTP_CONNECT_TIMEOUT))
        .timeout_recv_response(Some(HTTP_READ_TIMEOUT))
        .timeout_recv_body(Some(HTTP_READ_TIMEOUT))
        .timeout_global(Some(HTTP_TOTAL_TIMEOUT))
        .user_agent(USER_AGENT)
        .build();
    ureq::Agent::new_with_config(config)
}

fn transient(err: &ureq::Error) -> bool {
    use std::io::ErrorKind;
    match err {
        ureq::Error::StatusCode(408 | 429 | 500 | 502 | 503 | 504)
        | ureq::Error::Timeout(_)
        | ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed => true,
        ureq::Error::Io(err) => matches!(
            err.kind(),
            ErrorKind::TimedOut
                | ErrorKind::Interrupted
                | ErrorKind::WouldBlock
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionRefused
                | ErrorKind::ConnectionAborted
                | ErrorKind::UnexpectedEof
                | ErrorKind::NotConnected
        ),
        _ => false,
    }
}

fn retry<T>(
    mut request: impl FnMut() -> Result<T, ureq::Error>,
    mut sleep: impl FnMut(std::time::Duration),
) -> Result<T, ureq::Error> {
    for delay in [200, 500] {
        match request() {
            Err(err) if transient(&err) => sleep(std::time::Duration::from_millis(delay)),
            result => return result,
        }
    }
    request()
}

fn fetch(url: &str, limit: u64) -> Result<Vec<u8>, UpdateError> {
    retry(
        || {
            let response = http_agent().get(url).call()?;
            let mut bytes = Vec::new();
            response
                .into_body()
                .into_reader()
                .take(limit.saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(ureq::Error::Io)?;
            Ok(bytes)
        },
        std::thread::sleep,
    )
    .map_err(|err| UpdateError::Message(format!("업데이트 다운로드 실패: {err}")))
}

/// 아티팩트를 디스크에 직접 스트리밍한다: 상한 초과 시 중단하고
/// 해시는 증분 계산한다. 512MB를 RAM에 올리지 않는다 (I11).
fn fetch_to_file(
    url: &str,
    limit: u64,
    dest: &std::path::Path,
) -> Result<(u64, String), UpdateError> {
    use std::io::{Read, Write};
    let (len, hex) = retry(
        || {
            let response = http_agent().get(url).call()?;
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(ureq::Error::Io)?;
            }
            let mut out = std::fs::File::create(dest).map_err(ureq::Error::Io)?;
            let mut hasher = Sha256::new();
            let mut total: u64 = 0;
            let mut buf = [0u8; 65536];
            let mut reader = response.into_body().into_reader();
            loop {
                let n = reader.read(&mut buf).map_err(ureq::Error::Io)?;
                if n == 0 {
                    break;
                }
                total = total.saturating_add(n as u64);
                if total > limit {
                    drop(out);
                    let _ = std::fs::remove_file(dest);
                    return Err(ureq::Error::Io(std::io::Error::other(
                        "artifact exceeds declared size",
                    )));
                }
                hasher.update(&buf[..n]);
                out.write_all(&buf[..n]).map_err(ureq::Error::Io)?;
            }
            out.flush().map_err(ureq::Error::Io)?;
            Ok((total, hex::encode(hasher.finalize())))
        },
        std::thread::sleep,
    )
    .map_err(|err| UpdateError::Message(format!("업데이트 다운로드 실패: {err}")))?;
    Ok((len, hex))
}

pub fn download_and_verify(
    manifest: &UpdateManifest,
    dest: &std::path::Path,
) -> Result<(), UpdateError> {
    let (len, hex) = fetch_to_file(&manifest.artifact_url, manifest.size, dest)?;
    if len != manifest.size {
        let _ = std::fs::remove_file(dest);
        return Err(UpdateError::Message(
            "업데이트 파일 크기가 허용 범위를 벗어났습니다.".into(),
        ));
    }
    if hex != manifest.sha256 {
        let _ = std::fs::remove_file(dest);
        return Err(UpdateError::Message(
            "업데이트 파일 해시가 일치하지 않습니다.".into(),
        ));
    }
    Ok(())
}

pub fn check_for_update() -> Result<UpdateManifest, UpdateError> {
    let body = fetch(MANIFEST_URL, MAX_MANIFEST_BYTES as u64)?;
    parse_and_verify_manifest(&body, VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_transient_failures_but_not_invalid_requests() {
        let mut attempts = 0;
        let mut delays = Vec::new();
        let result = retry(
            || {
                attempts += 1;
                if attempts < 3 {
                    Err(ureq::Error::StatusCode(503))
                } else {
                    Ok(42)
                }
            },
            |d| delays.push(d.as_millis()),
        );
        assert_eq!(result.unwrap(), 42);
        assert_eq!(delays, [200, 500]);
        let mut attempts = 0;
        let result: Result<(), _> = retry(
            || {
                attempts += 1;
                Err(ureq::Error::StatusCode(404))
            },
            |_| panic!("must not retry"),
        );
        assert!(result.is_err());
        assert_eq!(attempts, 1);
    }
}
