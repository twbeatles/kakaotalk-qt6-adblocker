//! 상주 종료 결과 보고 (SRP: 종료 복원 결과의 요약·기록·조회만 담당).
//!
//! 트레이 상주는 콘솔이 없어 종료 코드(5=복원 실패)를 아무도 보지 못한다.
//! 종료 직전 결과를 한 줄 파일로 남겨 `--stop`·`--update`가 읽게 하고,
//! 트레이 알림 문구도 같은 판정에서 만든다.

use std::path::Path;

const RESTORED: &str = "restored";
const UNCONFIRMED: &str = "restore-unconfirmed";

/// 종료 복원 결과 요약.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitSummary {
    /// 변경분 복원이 모두 확인됐는가.
    pub restored_ok: bool,
    /// 사용자에게 보일 한 줄 문구 (트레이 알림·로그).
    pub message: String,
}

/// 종료 시 복원 결과를 판정한다.
///
/// - `layout_active`: 종료 직전 레이아웃 헬퍼가 적용을 유지하고 있었는가.
/// - `layout_error`: 헬퍼 복원 실패 사유 (`None`이면 복원 확인 또는 해당 없음).
/// - `restored_windows`·`failed_windows`: 레거시 창 저널 복원 결과.
/// - `journal_saved`: 복원 저널 저장 성공 여부.
pub fn summarize_exit(
    layout_active: bool,
    layout_error: Option<&str>,
    restored_windows: usize,
    failed_windows: usize,
    journal_saved: bool,
) -> ExitSummary {
    const RESTART_HINT: &str = "카카오톡을 재시작하면 원래 화면으로 돌아갑니다";
    if let Some(error) = layout_error {
        return ExitSummary {
            restored_ok: false,
            message: format!(
                "종료합니다: 광고 영역 복원을 확인하지 못했습니다 ({error}). {RESTART_HINT}"
            ),
        };
    }
    if failed_windows > 0 {
        return ExitSummary {
            restored_ok: false,
            message: format!(
                "종료합니다: 창 {failed_windows}개를 복원하지 못했습니다. {RESTART_HINT}"
            ),
        };
    }
    if !journal_saved {
        return ExitSummary {
            restored_ok: false,
            message: "종료합니다: 복원 기록을 저장하지 못했습니다 (로그 폴더를 확인하세요)"
                .to_string(),
        };
    }
    let message = if restored_windows > 0 {
        format!("종료합니다: 원래 화면으로 복원했습니다 (창 {restored_windows}개)")
    } else if layout_active {
        "종료합니다: 원래 화면으로 복원했습니다".to_string()
    } else {
        "종료합니다".to_string()
    };
    ExitSummary {
        restored_ok: true,
        message,
    }
}

/// 종료 결과를 기록한다. 첫 줄은 판정, 둘째 줄은 문구다.
pub fn write_exit_result(path: &Path, summary: &ExitSummary) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let verdict = if summary.restored_ok {
        RESTORED
    } else {
        UNCONFIRMED
    };
    std::fs::write(path, format!("{verdict}\n{}\n", summary.message))
}

/// 기록된 종료 결과를 읽는다. 없거나 알 수 없는 형식이면 `None`
/// (구버전 상주이거나 비정상 종료로 기록하지 못한 경우).
pub fn read_exit_result(path: &Path) -> Option<bool> {
    let text = std::fs::read_to_string(path).ok()?;
    match text.lines().next()?.trim() {
        RESTORED => Some(true),
        UNCONFIRMED => Some(false),
        _ => None,
    }
}

/// 이전 종료 결과를 지운다 (새 중지 요청 전에 잔재를 오인하지 않게).
pub fn clear_exit_result(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_failure_is_reported_as_unconfirmed() {
        let summary = summarize_exit(true, Some("레이아웃 복원 응답 대기 시간 초과"), 0, 0, true);
        assert!(!summary.restored_ok);
        assert!(summary.message.contains("복원을 확인하지 못했습니다"));
        assert!(summary.message.contains("대기 시간 초과"));
        assert!(summary.message.contains("재시작"));
    }

    #[test]
    fn window_failure_and_journal_failure_are_unconfirmed() {
        assert!(!summarize_exit(false, None, 2, 1, true).restored_ok);
        assert!(!summarize_exit(false, None, 0, 0, false).restored_ok);
    }

    #[test]
    fn default_reflow_success_does_not_report_zero_windows() {
        // 기본 리플로우 경로는 창 저널을 쓰지 않는다: "0개 창 복원"이 아니다.
        let summary = summarize_exit(true, None, 0, 0, true);
        assert!(summary.restored_ok);
        assert_eq!(summary.message, "종료합니다: 원래 화면으로 복원했습니다");
        assert!(!summary.message.contains('0'));
    }

    #[test]
    fn idle_exit_and_legacy_success_messages() {
        assert_eq!(
            summarize_exit(false, None, 0, 0, true).message,
            "종료합니다"
        );
        assert!(
            summarize_exit(false, None, 3, 0, true)
                .message
                .contains("창 3개")
        );
    }

    #[test]
    fn exit_result_round_trips_and_clears() {
        let dir = std::env::temp_dir().join(format!(
            "qt6adb-exit-report-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let path = dir.join("watch-exit.result");
        assert_eq!(read_exit_result(&path), None);
        write_exit_result(&path, &summarize_exit(true, None, 0, 0, true)).unwrap();
        assert_eq!(read_exit_result(&path), Some(true));
        write_exit_result(&path, &summarize_exit(true, Some("x"), 0, 0, true)).unwrap();
        assert_eq!(read_exit_result(&path), Some(false));
        std::fs::write(&path, "garbage\n").unwrap();
        assert_eq!(read_exit_result(&path), None);
        clear_exit_result(&path);
        assert_eq!(read_exit_result(&path), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
