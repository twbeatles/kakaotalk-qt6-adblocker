//! 헬퍼 종료 진단 보고.
//!
//! SRP: `runtime.log` 끝에서 진단 단서를 뽑아 종료 메시지를 만든다.
//! 헬퍼 기동·상태 판정·재시도 정책은 건드리지 않는다.

use std::fs;
use std::path::Path;

/// `runtime.log` 끝에서 진단 단서를 뽑는다 (최대 `max_chars`).
///
/// 헬퍼의 stdout(JSON 관측치, 수십 KB 가능)과 stderr(진단 한 줄)가 같은
/// 파일에 섞이므로 빈 줄·거대 JSON 한 줄은 건너뛰고 마지막 짧은 진단 줄을
/// 고른다. 헬퍼는 채팅 제목 등 개인정보를 남기지 않는다.
fn runtime_log_tail(control_dir: &Path, max_chars: usize) -> Option<String> {
    let bytes = fs::read(control_dir.join("runtime.log")).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut picked: Option<&str> = None;
    for line in text.lines().rev() {
        let line = line.trim();
        if line.is_empty() || line.len() > 300 {
            continue;
        }
        picked = Some(line);
        break;
    }
    let tail = picked?;
    if tail.chars().count() <= max_chars {
        return Some(tail.to_string());
    }
    Some(tail.chars().take(max_chars).collect())
}

/// 헬퍼가 메인 콘텐츠 없는 화면(잠금·로그인)이라 거부했는가.
/// 네이티브 `validate.c`의 `no-main-content` 사유와 동기화한다.
pub fn main_content_absent(error: &str) -> bool {
    error.contains("validate:ambiguous:no-main-content")
}

/// 헬퍼 종료 보고: exit 코드 + `runtime.log` 단서 + 로그 폴더 안내.
/// 풍선(`szInfo` 256 wchar)에서 잘리더라도 앱 로그에는 전체가 남는다.
pub(crate) fn describe_helper_exit(control_dir: &Path, code: impl std::fmt::Display) -> String {
    const HINT: &str = "트레이 [로그 폴더 열기]의 reflow-runtime/runtime.log 확인";
    match runtime_log_tail(control_dir, 150) {
        Some(tail) => format!("레이아웃 검증 실패 ({code}): {tail} · {HINT}"),
        None => format!("레이아웃 검증 실패 ({code}) · {HINT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::state::control_dir_for;
    use super::*;
    use std::path::PathBuf;

    static STATUS_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    fn control_with_runtime_log(body: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-reflow-logtail-{}-{}",
            std::process::id(),
            STATUS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        fs::create_dir_all(control_dir_for(&dir)).unwrap();
        fs::write(control_dir_for(&dir).join("runtime.log"), body).unwrap();
        dir
    }

    #[test]
    fn helper_exit_message_carries_tail_and_log_guidance() {
        // 거대 JSON 관측 줄은 건너뛰고 마지막 진단 한 줄을 골라낸다.
        let big = format!("{{\"nodes\": \"{}\"}}", "n".repeat(2000));
        let dir = control_with_runtime_log(&format!("{big}\nExpected one verified main window\n"));
        let message = describe_helper_exit(&control_dir_for(&dir), "exit code: 1");
        assert!(message.contains("exit code: 1"), "{message}");
        assert!(
            message.contains("Expected one verified main window"),
            "{message}"
        );
        assert!(message.contains("reflow-runtime/runtime.log"), "{message}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_screen_refusal_is_recognized_from_the_helper_tail() {
        let dir = control_with_runtime_log(
            "initial inspect refused (status 2 json_len=90 nodes=0 incomplete=0)\n\
             {\"refusal\":2,\"stage\":\"validate:ambiguous:no-main-content:n=145:loader=-1x-1:mainw=-1\"}\n",
        );
        let message = describe_helper_exit(&control_dir_for(&dir), "exit code: 1");
        assert!(main_content_absent(&message), "{message}");
        // 중복 후보 같은 일반 모호성·다른 실패는 대기로 보지 않는다.
        assert!(!main_content_absent(
            "{\"refusal\":2,\"stage\":\"validate:ambiguous::n=2314:loader=-1x-1:mainw=-1\"}"
        ));
        assert!(!main_content_absent("Expected one verified main window"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn helper_exit_message_without_log_still_guides_to_logs() {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-reflow-nolog-{}-{}",
            std::process::id(),
            STATUS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        fs::create_dir_all(control_dir_for(&dir)).unwrap();
        let message = describe_helper_exit(&control_dir_for(&dir), "exit code: 1");
        assert!(message.contains("exit code: 1"), "{message}");
        assert!(message.contains("reflow-runtime/runtime.log"), "{message}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
