//! 스냅샷 수집: 대상 PID로 범위를 좁힌 뒤 `WindowNode` 트리 구성.
//!
//! 전역 데스크톱 전체 수집 금지 — 검증된 KakaoTalk PID의 창만 수집한다 (I03, I11).

use qt6_core::{WindowNode, find_main_window};

use super::api::Win32Backend;

/// 스냅샷 한계 (I11 BoundedResources).
///
/// `MAX_TOP_WINDOWS`는 타깃 PID 보관 상한이다 (전역 열거 자름 상한이 아님).
/// `MAX_CHILD_DEPTH`는 광고 토큰 서브트리 탐색 깊이로, 실측 3홉
/// (배너 → Qt 자식 → `Chrome_WidgetWin_0` → `AdFit` 자식)에 여유를 둔다.
pub const MAX_TOP_WINDOWS: usize = 512;
pub const MAX_CHILD_DEPTH: usize = 6;
pub const MAX_CHILD_LINKS: usize = 64;
pub const ADFIT_TOKEN: &str = "AdFit NAS Advertisement";

#[derive(Debug, Clone, Default)]
pub struct SnapshotStats {
    pub top_seen: usize,
    pub top_kept: usize,
    pub adfit_probes: usize,
    pub incomplete: usize,
}

/// 대상 PID의 최상위 창만 수집해 `WindowNode` 목록으로 만든다.
///
/// `has_adfit_child`가 `None`이면 불완전 관찰로 표시하고 호출자는 무조작한다.
pub fn collect_snapshot<B: Win32Backend>(
    backend: &B,
    target_pid: u32,
    stats: &mut SnapshotStats,
) -> Vec<WindowNode> {
    collect_snapshot_with_token(backend, target_pid, stats, ADFIT_TOKEN)
}

pub fn collect_snapshot_with_token<B: Win32Backend>(
    backend: &B,
    target_pid: u32,
    stats: &mut SnapshotStats,
    token: &str,
) -> Vec<WindowNode> {
    let tops = backend.enum_top_windows();
    stats.top_seen = tops.len();

    let mut out = Vec::new();
    for hwnd in tops {
        let Some(pid) = backend.window_pid(hwnd) else {
            stats.incomplete += 1;
            continue;
        };
        if pid != target_pid {
            continue;
        }
        // 타깃 보관 상한: 전역 열거를 먼저 자르면 다른 앱 창이 타깃 광고창을
        // 밀어내 탐지 누락(미차단)이 발생한다. 필터 뒤에 적용하고 초과분은
        // `incomplete`으로 보고한다 (I06/I11). 관찰(`Engine::shadow`)은 이 값을
        // 라운드 전체 게이트에 넘긴다. 적용(`Engine::apply`)은 노드별 불완전만
        // 게이트에 넘긴다: 빠진 창은 은닉 대상이 될 수 없고, 강한 판정은 메인
        // 창·소유자·AdFit 근거를 모두 요구하므로 누락이 오탐을 만들지 않는다.
        if out.len() >= MAX_TOP_WINDOWS {
            stats.incomplete += 1;
            continue;
        }
        let Some(mut node) = backend.window_detail(hwnd) else {
            stats.incomplete += 1;
            continue;
        };
        // HWND may be destroyed/reused between the PID query and detail read.
        if node.pid != target_pid {
            stats.incomplete += 1;
            continue;
        }
        // 그래프 링크용 자식 목록 (상한 적용). 실패해도 전체를 버리지 않는다.
        let mut kids = backend.child_windows(hwnd);
        kids.truncate(MAX_CHILD_LINKS);
        node.children = kids;
        stats.adfit_probes += 1;
        node.has_adfit_child = if token.trim().is_empty() {
            None
        } else {
            backend.subtree_has_token(hwnd, token, MAX_CHILD_DEPTH)
        };
        if node.has_adfit_child.is_none() {
            stats.incomplete += 1;
        }
        out.push(node);
    }
    stats.top_kept = out.len();
    out.sort_by_key(|n| n.hwnd);
    out
}

/// 스냅샷 빌더: 수집 + 메인 창 식별을 한 번에.
pub struct SnapshotBuilder<'a, B: Win32Backend> {
    backend: &'a B,
    target_pid: u32,
    ad_token: &'a str,
}

impl<'a, B: Win32Backend> SnapshotBuilder<'a, B> {
    pub fn new(backend: &'a B, target_pid: u32) -> Self {
        Self {
            backend,
            target_pid,
            ad_token: ADFIT_TOKEN,
        }
    }

    pub fn with_ad_token(mut self, token: &'a str) -> Self {
        self.ad_token = token;
        self
    }

    pub fn build(&self) -> (Vec<WindowNode>, Option<WindowNode>, SnapshotStats) {
        let mut stats = SnapshotStats::default();
        let nodes =
            collect_snapshot_with_token(self.backend, self.target_pid, &mut stats, self.ad_token);
        let main = find_main_window(&nodes).cloned();
        (nodes, main, stats)
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;
    use crate::Win32Error;

    struct ReusedWindow;
    impl Win32Backend for ReusedWindow {
        fn enum_top_windows(&self) -> Vec<i64> {
            vec![7]
        }
        fn window_pid(&self, _: i64) -> Option<u32> {
            Some(42)
        }
        fn window_detail(&self, _: i64) -> Option<WindowNode> {
            Some(WindowNode {
                hwnd: 7,
                pid: 43,
                class_name: "ForeignWindow".into(),
                title: "foreign private title".into(),
                visible: true,
                rect: qt6_core::Rect {
                    left: 0,
                    top: 0,
                    right: 100,
                    bottom: 100,
                },
                style: 0,
                ex_style: 0,
                owner: 0,
                parent: 0,
                children: vec![],
                has_adfit_child: None,
            })
        }
        fn child_windows(&self, _: i64) -> Vec<i64> {
            panic!("must not probe a foreign window")
        }
        fn subtree_has_token(&self, _: i64, _: &str, _: usize) -> Option<bool> {
            panic!("must not probe a foreign subtree")
        }
        fn hide_window(&mut self, hwnd: i64) -> Result<(), Win32Error> {
            Err(Win32Error::Gone(hwnd))
        }
        fn show_window_noactivate(&mut self, hwnd: i64) -> Result<(), Win32Error> {
            Err(Win32Error::Gone(hwnd))
        }
        fn is_window(&self, _: i64) -> bool {
            true
        }
    }

    #[test]
    fn changed_pid_between_filter_and_detail_is_excluded_before_subtree_scan() {
        let mut stats = SnapshotStats::default();
        assert!(collect_snapshot(&ReusedWindow, 42, &mut stats).is_empty());
        assert_eq!(stats.incomplete, 1);
        assert_eq!(stats.adfit_probes, 0);
    }
}
