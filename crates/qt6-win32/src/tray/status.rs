//! 트레이 표시 스냅샷·문구 (SRP: Win32 없는 순수 렌더링, 단위 테스트).

/// 툴팁·메뉴 헤더용 스냅샷. watch 루프가 매 틱 채워서 넘긴다.
#[derive(Debug, Clone, Default)]
pub struct TraySnapshot {
    /// 차단 모드 (apply_mode).
    pub enabled: bool,
    /// 로그인 자동 시작 등록 여부.
    pub startup: bool,
    /// 후크 없음 → 주기 재평가 폴백 중.
    pub hook_degraded: bool,
    /// 누적 라운드.
    pub rounds: u64,
    /// 최근 라운드 확정 광고 수.
    pub confirmed_ads: u32,
    /// 누적 은닉 수 (레거시 경로).
    pub hidden_total: u32,
    /// 누적 복원 실패 수.
    pub restore_failures: u32,
    /// 메인 창 미식별 중.
    pub main_missing: bool,
    /// 최근 상태 한 줄 (폴백).
    pub last_status: String,
    /// 기본(레이아웃 정리) 경로인가. 이 경로는 창을 숨기지 않으므로 광고·숨김
    /// 카운터 대신 레이아웃 정리 상태를 보인다.
    pub layout_mode: bool,
    /// 레이아웃 실행기가 정리를 유지 중인가 (`layout_mode`에서만 의미).
    pub layout_active: bool,
    /// 확인된 새 버전. 있으면 메뉴 [업데이트 설치]가 켜진다.
    pub update_available: Option<String>,
}

/// 차단 상태 한 줄. 레이아웃 정리 경로는 정리 유지 여부를, 외부 숨김
/// 경로(`--no-reflow`)·관찰은 광고·숨김 카운터를 보인다.
fn counter_line(snapshot: &TraySnapshot) -> String {
    if snapshot.layout_mode && snapshot.enabled {
        format!(
            "차단 {} · {}라운드 · 레이아웃 {}",
            on_off(snapshot.enabled),
            snapshot.rounds,
            if snapshot.layout_active {
                "정리 유지 중"
            } else {
                "정리 대기"
            },
        )
    } else {
        format!(
            "차단 {} · {}라운드 · 광고 {}건 · 숨김 {}건",
            on_off(snapshot.enabled),
            snapshot.rounds,
            snapshot.confirmed_ads,
            snapshot.hidden_total,
        )
    }
}

/// 알림 영역 툴팁 한 장 (NIF_TIP, 127 wchar 상한).
pub fn tray_tooltip(snapshot: &TraySnapshot) -> String {
    let mut text = format!("카카오톡 Qt6 광고 차단기\n{}", counter_line(snapshot));
    if snapshot.restore_failures > 0 {
        text.push_str(&format!("\n복원 실패 {}건", snapshot.restore_failures));
    }
    if snapshot.hook_degraded {
        text.push_str("\n후크 없음 · 주기 재평가 중");
    }
    if snapshot.main_missing {
        text.push_str("\n메인 창 미식별(판정 보류)");
    }
    truncate_utf16(&text, 127)
}

/// 상태 보기 풍선 본문 (`szInfo`, 256 wchar 상한).
///
/// 과거에는 최근 한 줄(`last_status`)만 띄워 레이아웃 실패 시
/// "exit code: 1 ... runtime.log" 같은 원시 실패문만 보였다.
/// 헤더 줄 + 최근 상태를 함께 보여 맥락(모드·라운드·카운터)을 잃지 않는다.
pub fn tray_status_balloon(snapshot: &TraySnapshot) -> String {
    let mut lines = tray_menu_lines(snapshot);
    let status = snapshot.last_status.trim();
    if !status.is_empty() && !lines.iter().any(|l| l == status) {
        lines.push(format!("상태: {status}"));
    }
    truncate_utf16(&lines.join("\n"), 255)
}

/// 메뉴 상단 회색 헤더 줄들.
pub fn tray_menu_lines(snapshot: &TraySnapshot) -> Vec<String> {
    let mut lines = vec![
        "카카오톡 Qt6 광고 차단기".to_string(),
        counter_line(snapshot),
    ];
    if let Some(version) = &snapshot.update_available {
        lines.push(format!("새 버전 v{version} 설치 가능"));
    }
    if snapshot.restore_failures > 0 {
        lines.push(format!(
            "복원 실패 {}건 (초기화 가능)",
            snapshot.restore_failures
        ));
    }
    if snapshot.hook_degraded {
        lines.push("후크 없음 · 주기 재평가 중".into());
    }
    if snapshot.main_missing {
        lines.push("메인 창 미식별(판정 보류)".into());
    }
    lines
}

fn on_off(value: bool) -> &'static str {
    if value { "ON" } else { "OFF" }
}

fn truncate_utf16(text: &str, max_units: usize) -> String {
    if text.encode_utf16().count() <= max_units {
        return text.to_string();
    }
    let mut out = String::new();
    let mut units = 0usize;
    for ch in text.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        units += len;
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> TraySnapshot {
        TraySnapshot {
            enabled: true,
            startup: true,
            hook_degraded: true,
            rounds: 12,
            confirmed_ads: 1,
            hidden_total: 3,
            restore_failures: 2,
            main_missing: true,
            last_status: "관찰 중".into(),
            ..TraySnapshot::default()
        }
    }

    #[test]
    fn layout_mode_reports_layout_state_not_window_counters() {
        // 레이아웃 정리 경로는 창을 숨기지 않으므로 0건 카운터를 보이지 않는다.
        let mut snap = TraySnapshot {
            enabled: true,
            layout_mode: true,
            layout_active: true,
            rounds: 7,
            ..TraySnapshot::default()
        };
        let tip = tray_tooltip(&snap);
        assert!(tip.contains("레이아웃 정리 유지 중"), "{tip}");
        assert!(!tip.contains("광고 0건"), "{tip}");
        snap.layout_active = false;
        assert!(tray_tooltip(&snap).contains("정리 대기"));
        // 차단을 끄면 관찰 카운터로 돌아간다.
        snap.enabled = false;
        assert!(tray_tooltip(&snap).contains("광고 0건"));
    }

    #[test]
    fn menu_lines_announce_available_update() {
        let snap = TraySnapshot {
            update_available: Some("0.2.0".into()),
            ..TraySnapshot::default()
        };
        assert!(
            tray_menu_lines(&snap)
                .iter()
                .any(|l| l.contains("새 버전 v0.2.0"))
        );
        assert!(
            !tray_menu_lines(&TraySnapshot::default())
                .iter()
                .any(|l| l.contains("새 버전"))
        );
    }

    #[test]
    fn menu_lines_report_counters_and_flags() {
        let lines = tray_menu_lines(&full());
        assert!(lines.iter().any(|l| l.contains("차단 ON")));
        assert!(lines.iter().any(|l| l.contains("12라운드")));
        assert!(lines.iter().any(|l| l.contains("광고 1건")));
        assert!(lines.iter().any(|l| l.contains("숨김 3건")));
        assert!(lines.iter().any(|l| l.contains("복원 실패 2건")));
        assert!(lines.iter().any(|l| l.contains("후크 없음")));
        assert!(lines.iter().any(|l| l.contains("메인 창 미식별")));
    }

    #[test]
    fn menu_lines_omit_clean_rows() {
        let lines = tray_menu_lines(&TraySnapshot::default());
        assert!(!lines.iter().any(|l| l.contains("복원 실패")));
        assert!(!lines.iter().any(|l| l.contains("후크 없음")));
        assert!(!lines.iter().any(|l| l.contains("메인 창 미식별")));
    }

    #[test]
    fn tooltip_fits_the_win32_limit() {
        let mut snap = full();
        snap.rounds = u64::MAX;
        snap.last_status = "x".repeat(500);
        let tip = tray_tooltip(&snap);
        assert!(tip.encode_utf16().count() <= 127);
        assert!(tip.starts_with("카카오톡 Qt6 광고 차단기"));
    }

    #[test]
    fn status_balloon_keeps_counters_with_failure_context() {
        let mut snap = full();
        snap.last_status =
            "레이아웃 정리 중단: 레이아웃 검증 실패 (exit code: 1). runtime.log를 확인하세요 · 5초 후 다시 시도"
                .into();
        let body = tray_status_balloon(&snap);
        // 원시 실패문만 던지지 않고 모드·카운터 맥락을 함께 보여준다.
        assert!(body.contains("차단 ON"), "{body}");
        assert!(body.contains("12라운드"), "{body}");
        assert!(body.contains("exit code: 1"), "{body}");
        assert!(body.contains("상태: "), "{body}");
        assert!(body.encode_utf16().count() <= 255, "{body}");
    }

    #[test]
    fn status_balloon_without_last_status_has_no_status_row() {
        let body = tray_status_balloon(&TraySnapshot::default());
        assert!(!body.contains("상태: "), "{body}");
        assert!(body.contains("차단 OFF"), "{body}");
    }

    #[test]
    fn status_balloon_truncates_on_char_boundary() {
        let mut snap = full();
        snap.last_status = "가".repeat(500);
        let body = tray_status_balloon(&snap);
        assert!(body.encode_utf16().count() <= 255);
        assert!(body.starts_with("카카오톡 Qt6 광고 차단기"));
    }
}
