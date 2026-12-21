//! 트레이 표시 스냅샷·문구 (SRP: Win32 없는 순수 렌더링, 단위 테스트).
//!
//! 사용자에게 보이는 문구는 내부 용어(라운드·후크·판정 보류)를 쓰지 않는다.
//! 한 줄 상태 요약([`status_headline`])을 툴팁·메뉴·풍선이 공유하고,
//! 사용자가 손써야 하는 일은 [`TraySnapshot::notice`]로 따로 드러낸다.
//! 진단용 세부(이벤트 후크 폴백 등)는 [상태 보기] 풍선에만 남긴다.

/// 툴팁·메뉴 헤더용 스냅샷. watch 루프가 매 틱 채워서 넘긴다.
#[derive(Debug, Clone, Default)]
pub struct TraySnapshot {
    /// 차단 모드 (apply_mode, 사용자 의도).
    pub enabled: bool,
    /// 로그인 자동 시작 등록 여부.
    pub startup: bool,
    /// 후크 없음 → 주기 재평가 폴백 중.
    pub hook_degraded: bool,
    /// 누적 라운드 (진단용, 사용자 문구에는 쓰지 않는다).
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
    /// 확인된 새 버전. 있으면 메뉴 [업데이트 설치]가 나타난다.
    pub update_available: Option<String>,
    /// 카카오톡을 기다리는 중 (대상 프로세스 없음).
    pub waiting: bool,
    /// 빌드 검증 실패 등으로 변경을 보류 중 (`waiting`과 별개).
    pub suspended: bool,
    /// 사용자가 확인해야 할 문제 한 줄 (정리 실패·저장 실패 등).
    pub notice: Option<String>,
    /// 앱 버전 (`0.1.16`). 비어 있으면 표시하지 않는다.
    pub version: String,
}

/// 트레이 아이콘 표시 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayVisual {
    /// 차단이 켜져 있고 동작할 수 있다 (카카오톡 대기 포함): 컬러 아이콘.
    Active,
    /// 차단 꺼짐·관찰 전용·검증 보류: 회색 아이콘.
    Inactive,
}

/// 아이콘 색으로 "지금 차단이 켜져 있는가"를 한눈에 보이게 한다.
pub fn tray_visual(snapshot: &TraySnapshot) -> TrayVisual {
    if snapshot.enabled && (snapshot.waiting || !snapshot.suspended) {
        TrayVisual::Active
    } else {
        TrayVisual::Inactive
    }
}

/// 사용자용 한 줄 상태. 툴팁·메뉴 헤더·상태 풍선이 같은 문구를 쓴다.
pub fn status_headline(snapshot: &TraySnapshot) -> String {
    if !snapshot.enabled {
        return if snapshot.layout_mode {
            "차단 꺼짐 · 광고가 그대로 보입니다".to_string()
        } else {
            format!(
                "차단 꺼짐 · 관찰만 (광고 {}건 감지)",
                snapshot.confirmed_ads
            )
        };
    }
    if snapshot.waiting {
        return "차단 켜짐 · 카카오톡 실행 대기 중".to_string();
    }
    if snapshot.suspended {
        return "차단 보류 · 지원 확인되지 않은 카카오톡 버전".to_string();
    }
    if snapshot.layout_mode {
        if snapshot.layout_active {
            "차단 켜짐 · 광고 영역 정리됨".to_string()
        } else {
            "차단 켜짐 · 광고 영역 정리 대기".to_string()
        }
    } else {
        format!("차단 켜짐 · 광고 창 {}개 숨김", snapshot.hidden_total)
    }
}

fn title_line(snapshot: &TraySnapshot) -> String {
    if snapshot.version.is_empty() {
        "카카오톡 Qt6 광고 차단기".to_string()
    } else {
        format!("카카오톡 Qt6 광고 차단기 v{}", snapshot.version)
    }
}

fn notice_text(snapshot: &TraySnapshot) -> Option<&str> {
    snapshot
        .notice
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
}

/// 알림 영역 툴팁 한 장 (NIF_TIP, 127 wchar 상한).
pub fn tray_tooltip(snapshot: &TraySnapshot) -> String {
    let mut text = format!("카카오톡 Qt6 광고 차단기\n{}", status_headline(snapshot));
    if snapshot.update_available.is_some() {
        text.push_str("\n새 버전 설치 가능");
    }
    if snapshot.restore_failures > 0 {
        text.push_str(&format!("\n복원 실패 {}건", snapshot.restore_failures));
    }
    if notice_text(snapshot).is_some() {
        text.push_str("\n⚠ 확인 필요 · 아이콘을 클릭하세요");
    }
    truncate_utf16(&text, 127)
}

/// 상태 보기 풍선 본문 (`szInfo`, 256 wchar 상한).
///
/// 제목은 풍선 제목(앱 이름)이 맡으므로 본문은 상태 요약부터 시작한다.
/// 원시 실패문만 던지지 않고 요약·확인 필요·최근 상태를 함께 보여 맥락을
/// 잃지 않는다. 진단용 세부는 끝에 두어 잘려도 핵심이 남게 한다.
pub fn tray_status_balloon(snapshot: &TraySnapshot) -> String {
    let headline = status_headline(snapshot);
    let mut lines = vec![headline.clone()];
    let status = snapshot.last_status.trim();
    let notice = notice_text(snapshot);
    if let Some(notice) = notice {
        lines.push(format!("⚠ {notice}"));
    }
    if !status.is_empty() && status != headline && Some(status) != notice {
        lines.push(format!("최근 상태: {status}"));
    }
    if let Some(version) = &snapshot.update_available {
        lines.push(format!(
            "새 버전 v{version} 설치 가능 (메뉴 [업데이트 설치])"
        ));
    }
    if snapshot.restore_failures > 0 {
        lines.push(format!("복원 실패 {}건", snapshot.restore_failures));
    }
    if !snapshot.waiting {
        if snapshot.hook_degraded {
            lines.push("창 이벤트 감지 불가 · 주기 점검으로 동작".into());
        }
        if snapshot.main_missing && !snapshot.layout_mode {
            lines.push("카카오톡 메인 창 확인 중".into());
        }
    }
    if !snapshot.version.is_empty() {
        lines.push(format!("버전 v{}", snapshot.version));
    }
    truncate_utf16(&lines.join("\n"), 255)
}

/// 메뉴 항목 한 줄에 넣을 수 있는 확인 필요 문구 길이.
const MENU_NOTICE_CHARS: usize = 48;

/// 메뉴 상단 회색 헤더 줄들.
pub fn tray_menu_lines(snapshot: &TraySnapshot) -> Vec<String> {
    let mut lines = vec![title_line(snapshot), status_headline(snapshot)];
    if let Some(notice) = notice_text(snapshot) {
        lines.push(format!("⚠ {}", ellipsize(notice, MENU_NOTICE_CHARS)));
    }
    if let Some(version) = &snapshot.update_available {
        lines.push(format!("새 버전 v{version} 설치 가능"));
    }
    if snapshot.restore_failures > 0 {
        lines.push(format!("복원 실패 {}건", snapshot.restore_failures));
    }
    lines
}

fn ellipsize(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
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
            version: "0.1.16".into(),
            ..TraySnapshot::default()
        }
    }

    #[test]
    fn headline_uses_plain_language_without_internal_terms() {
        let mut snap = TraySnapshot {
            enabled: true,
            layout_mode: true,
            layout_active: true,
            rounds: 7,
            ..TraySnapshot::default()
        };
        let all = [
            status_headline(&snap),
            tray_tooltip(&snap),
            tray_menu_lines(&snap).join("\n"),
        ];
        for text in all {
            assert!(!text.contains("라운드"), "{text}");
            assert!(!text.contains("후크"), "{text}");
            assert!(!text.contains("판정 보류"), "{text}");
            assert!(!text.contains("광고 0건"), "{text}");
        }
        assert_eq!(status_headline(&snap), "차단 켜짐 · 광고 영역 정리됨");
        snap.layout_active = false;
        assert!(status_headline(&snap).contains("정리 대기"));
        snap.enabled = false;
        assert!(status_headline(&snap).contains("차단 꺼짐"));
    }

    #[test]
    fn headline_distinguishes_waiting_suspended_and_legacy() {
        // 대기 중에는 suspended도 켜져 있다 (begin: pid==0 → suspended).
        let waiting = TraySnapshot {
            enabled: true,
            waiting: true,
            suspended: true,
            layout_mode: true,
            ..TraySnapshot::default()
        };
        assert!(status_headline(&waiting).contains("카카오톡 실행 대기"));
        let suspended = TraySnapshot {
            enabled: true,
            suspended: true,
            layout_mode: true,
            ..TraySnapshot::default()
        };
        assert!(status_headline(&suspended).contains("차단 보류"));
        let legacy = TraySnapshot {
            enabled: true,
            hidden_total: 3,
            ..TraySnapshot::default()
        };
        assert!(status_headline(&legacy).contains("광고 창 3개 숨김"));
        let observe = TraySnapshot {
            confirmed_ads: 2,
            ..TraySnapshot::default()
        };
        assert!(status_headline(&observe).contains("광고 2건 감지"));
    }

    #[test]
    fn visual_is_active_only_when_blocking_can_run() {
        let mut snap = TraySnapshot {
            enabled: true,
            ..TraySnapshot::default()
        };
        assert_eq!(tray_visual(&snap), TrayVisual::Active);
        snap.waiting = true;
        snap.suspended = true;
        assert_eq!(tray_visual(&snap), TrayVisual::Active, "대기는 켜짐");
        snap.waiting = false;
        assert_eq!(tray_visual(&snap), TrayVisual::Inactive, "검증 보류");
        snap.suspended = false;
        snap.enabled = false;
        assert_eq!(tray_visual(&snap), TrayVisual::Inactive, "차단 꺼짐");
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
        assert!(tray_tooltip(&snap).contains("새 버전"));
        assert!(
            !tray_menu_lines(&TraySnapshot::default())
                .iter()
                .any(|l| l.contains("새 버전"))
        );
    }

    #[test]
    fn menu_lines_show_version_headline_and_failures() {
        let lines = tray_menu_lines(&full());
        assert_eq!(lines[0], "카카오톡 Qt6 광고 차단기 v0.1.16");
        assert!(lines.iter().any(|l| l.contains("광고 창 3개 숨김")));
        assert!(lines.iter().any(|l| l.contains("복원 실패 2건")));
        // 진단용 세부는 메뉴에 올리지 않는다.
        assert!(!lines.iter().any(|l| l.contains("이벤트")));
    }

    #[test]
    fn menu_lines_omit_clean_rows() {
        let lines = tray_menu_lines(&TraySnapshot::default());
        assert_eq!(lines[0], "카카오톡 Qt6 광고 차단기");
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn notice_is_surfaced_and_ellipsized_in_menu() {
        let snap = TraySnapshot {
            enabled: true,
            layout_mode: true,
            notice: Some("레이아웃 정리 중단: ".to_string() + &"가".repeat(100)),
            ..TraySnapshot::default()
        };
        let lines = tray_menu_lines(&snap);
        let notice = lines.iter().find(|l| l.starts_with("⚠ ")).unwrap();
        assert!(notice.chars().count() <= MENU_NOTICE_CHARS + 2, "{notice}");
        assert!(notice.ends_with('…'));
        assert!(tray_tooltip(&snap).contains("확인 필요"));
        let blank = TraySnapshot {
            notice: Some("  ".into()),
            ..TraySnapshot::default()
        };
        assert!(!tray_tooltip(&blank).contains("확인 필요"));
    }

    #[test]
    fn tooltip_fits_the_win32_limit() {
        let mut snap = full();
        snap.rounds = u64::MAX;
        snap.last_status = "x".repeat(500);
        snap.notice = Some("y".repeat(500));
        snap.update_available = Some("9.9.9".into());
        let tip = tray_tooltip(&snap);
        assert!(tip.encode_utf16().count() <= 127);
        assert!(tip.starts_with("카카오톡 Qt6 광고 차단기"));
    }

    #[test]
    fn status_balloon_keeps_context_with_failure_detail() {
        let mut snap = full();
        snap.layout_mode = true;
        snap.last_status =
            "레이아웃 정리 중단: 레이아웃 검증 실패 (exit code: 1). runtime.log를 확인하세요 · 5초 후 다시 시도"
                .into();
        let body = tray_status_balloon(&snap);
        // 원시 실패문만 던지지 않고 상태 요약을 함께 보여준다.
        assert!(body.starts_with("차단 켜짐"), "{body}");
        assert!(body.contains("exit code: 1"), "{body}");
        assert!(body.contains("최근 상태: "), "{body}");
        assert!(body.encode_utf16().count() <= 255, "{body}");
    }

    #[test]
    fn status_balloon_does_not_repeat_notice_as_recent_status() {
        let snap = TraySnapshot {
            enabled: true,
            layout_mode: true,
            last_status: "정리 실패".into(),
            notice: Some("정리 실패".into()),
            ..TraySnapshot::default()
        };
        let body = tray_status_balloon(&snap);
        assert_eq!(body.matches("정리 실패").count(), 1, "{body}");
    }

    #[test]
    fn status_balloon_without_last_status_has_no_status_row() {
        let body = tray_status_balloon(&TraySnapshot::default());
        assert!(!body.contains("최근 상태: "), "{body}");
        assert!(body.contains("차단 꺼짐"), "{body}");
    }

    #[test]
    fn status_balloon_keeps_diagnostics_out_while_waiting() {
        let snap = TraySnapshot {
            enabled: true,
            waiting: true,
            hook_degraded: true,
            main_missing: true,
            ..TraySnapshot::default()
        };
        let body = tray_status_balloon(&snap);
        assert!(!body.contains("이벤트"), "{body}");
        assert!(!body.contains("메인 창"), "{body}");
    }

    #[test]
    fn status_balloon_truncates_on_char_boundary() {
        let mut snap = full();
        snap.last_status = "가".repeat(500);
        let body = tray_status_balloon(&snap);
        assert!(body.encode_utf16().count() <= 255);
        assert!(body.starts_with("차단 켜짐"));
    }
}
