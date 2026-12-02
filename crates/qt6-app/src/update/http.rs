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
    let (len, hex) =
        fetch_to_file(&manifest.artifact_url, manifest.size, dest).inspect_err(|_| {
            let _ = std::fs::remove_file(dest);
        })?;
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

    fn fixture_server(
        responses: Vec<(u16, &'static str)>,
    ) -> (String, std::thread::JoinHandle<usize>) {
        fixture_server_with_lengths(
            responses
                .into_iter()
                .map(|(status, body)| (status, body, body.len()))
                .collect(),
        )
    }

    fn fixture_server_with_lengths(
        responses: Vec<(u16, &'static str, usize)>,
    ) -> (String, std::thread::JoinHandle<usize>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/fixture", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let mut served = 0;
            for (status, body, length) in responses {
                let mut socket = loop {
                    if let Ok((socket, _)) = listener.accept() {
                        break socket;
                    }
                    assert!(
                        std::time::Instant::now() < deadline,
                        "fixture request timed out"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(5));
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                    .unwrap();
                let mut request = [0; 4096];
                let mut used = 0;
                loop {
                    let count = socket.read(&mut request[used..]).unwrap();
                    assert!(count > 0, "request ended before headers");
                    used += count;
                    if request[..used].windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                        break;
                    }
                    assert!(used < request.len(), "fixture request too large");
                }
                write!(socket, "HTTP/1.1 {status} Fixture\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}").unwrap();
                served += 1;
            }
            served
        });
        (url, thread)
    }

    #[test]
    fn real_http_retries_503_and_rejects_404() {
        let (url, server) = fixture_server(vec![(503, "busy"), (200, "payload")]);
        assert_eq!(fetch(&url, 100).unwrap(), b"payload");
        assert_eq!(server.join().unwrap(), 2);
        let (url, server) = fixture_server(vec![(404, "missing")]);
        assert!(fetch(&url, 100).is_err());
        assert_eq!(server.join().unwrap(), 1);
    }

    #[test]
    fn downloaded_artifact_rejects_hash_and_size_mismatches() {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for declared_size in [3, 7] {
            let (url, server) = fixture_server(vec![(200, "payload")]);
            let path = std::env::temp_dir().join(format!(
                "qt6adb-http-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            let manifest = UpdateManifest {
                version: "1.0.0".into(),
                tag: "v1.0.0".into(),
                artifact_url: url,
                sha256: "0".repeat(64),
                size: declared_size,
            };
            assert!(download_and_verify(&manifest, &path).is_err());
            assert!(
                !path.exists(),
                "unverified artifact must not remain installable"
            );
            assert_eq!(server.join().unwrap(), 1);
        }
    }

    #[test]
    fn interrupted_artifact_body_cleans_partial_file() {
        let (url, server) = fixture_server_with_lengths(vec![(200, "partial", 19)]);
        let path = std::env::temp_dir().join(format!("qt6adb-http-partial-{}", std::process::id()));
        let manifest = UpdateManifest {
            version: "1.0.0".into(),
            tag: "v1.0.0".into(),
            artifact_url: url,
            sha256: "0".repeat(64),
            size: 19,
        };
        assert!(download_and_verify(&manifest, &path).is_err());
        assert_eq!(server.join().unwrap(), 1);
        assert!(!path.exists());
    }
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
