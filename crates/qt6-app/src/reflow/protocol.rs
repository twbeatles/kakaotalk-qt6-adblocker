//! 내장 레이아웃 실행기 페이로드·프로토콜 대조.
//!
//! SRP: 빌드 산출물(`target/reflow-helper`)과 실행기 프로토콜의 동기화만
//! 담당한다. 상태 파일·진단·생명주기는 건드리지 않는다.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

include!(concat!(env!("OUT_DIR"), "/reflow_payload.rs"));

pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 내장 레이아웃 실행기 프로토콜 버전. `native/reflow/reflow_proto.h`의
/// `REFLOW_PROTOCOL`과 동기화한다 (한쪽을 바꾸면 다른 쪽도 바꾼다).
pub const REFLOW_PROTOCOL: &str = "qt6-reflow/2";

/// 내장 실행기 부재 시 사용자에게 보여줄 복구 안내.
/// 스크립트명은 실제 파일(`scripts/build_native_reflow.ps1`)과 일치해야 한다.
pub(crate) fn missing_helper_message() -> String {
    "내장 레이아웃 실행기가 없습니다. scripts/build_native_reflow.ps1 후 다시 빌드하세요"
        .to_string()
}

pub fn bundled_helper_available() -> bool {
    !HELPER_BYTES.is_empty()
}

/// 헬퍼 기동 전 프로토콜 대조. 불일치면 30초 초기화 대기를 타기 전에
/// 즉시 명확한 에러로 실패한다.
pub(crate) fn verify_helper_protocol(helper: &Path) -> Result<(), String> {
    use std::io::Read as _;
    let mut child = Command::new(helper)
        .arg("--protocol-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("레이아웃 실행기 기동 실패: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(_) => break,
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("레이아웃 실행기 프로토콜 확인 시간 초과".to_string());
            }
        }
    }
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    let _ = child.wait();
    if out.trim() == REFLOW_PROTOCOL {
        Ok(())
    } else {
        Err(format!(
            "레이아웃 실행기 프로토콜 불일치 (expected {REFLOW_PROTOCOL}): scripts/build_native_reflow.ps1로 내장 실행기를 다시 빌드하세요"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::state::STATE_LOADER_REPLACED;
    use super::*;

    #[test]
    fn protocol_matches_native_header() {
        let header = include_str!("../../../../native/reflow/reflow_proto.h");
        assert!(
            header.contains(&format!("#define REFLOW_PROTOCOL \"{REFLOW_PROTOCOL}\"")),
            "reflow_proto.h와 프로토콜 문자열이 같아야 한다"
        );
        assert!(
            header.contains(&format!("#define ST_REPLACED \"{STATE_LOADER_REPLACED}\"")),
            "Loader 교체 상태 문자열이 같아야 한다"
        );
    }

    #[test]
    fn missing_helper_message_names_real_build_script() {
        assert!(
            missing_helper_message().contains("build_native_reflow.ps1"),
            "안내 메시지는 실제 스크립트명을 가리켜야 한다"
        );
    }
}
