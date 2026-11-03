//! 자식 프로세스 환경 살균 (SRP: handshake·부트로더 마커 제거만 담당).
//!
//! 준비 handshake 파일 경로와 PyInstaller 잔재가 자식에게 새지 않게 한다.

use std::process::Command;

use super::READY_FILE_ENV;

/// 자식에게 새면 안 되는 변수인지.
pub fn should_strip_env_var(name: &str) -> bool {
    name == READY_FILE_ENV
        || name == "_MEIPASS"
        || name.starts_with("_PYI_")
        || name.starts_with("_MEI_")
}

/// 자식에게 직접 설정됐을 수 있는 알려진 키 (와일드카드 열거 불가분).
const KNOWN_STRIP_KEYS: &[&str] = &[
    READY_FILE_ENV,
    "_MEIPASS",
    "_MEIPASS2",
    "_PYI_APPLICATION_HOME_DIR",
    "_PYI_ARCHIVE_FILE",
    "_PYI_PARENT_PROCESS_LEVEL",
    "_MEI_TMPDIR",
];

/// handshake/부트로더 마커를 자식 명령 환경에서 제거한다.
pub fn sanitize_command_env(cmd: &mut Command) {
    let polluted: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| should_strip_env_var(k))
        .collect();
    for key in polluted {
        cmd.env_remove(&key);
    }
    for key in KNOWN_STRIP_KEYS {
        cmd.env_remove(key);
    }
}
