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
        // 그래프 링크용 자식 목록 (상한 적용). 실패해도 전체를 버리지 않는다.
        let mut kids = backend.child_windows(hwnd);
        kids.truncate(MAX_CHILD_LINKS);
        node.children = kids;
        stats.adfit_probes += 1;
        node.has_adfit_child = backend.subtree_has_token(hwnd, ADFIT_TOKEN, MAX_CHILD_DEPTH);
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
}

impl<'a, B: Win32Backend> SnapshotBuilder<'a, B> {
    pub fn new(backend: &'a B, target_pid: u32) -> Self {
        Self {
            backend,
            target_pid,
        }
    }

    pub fn build(&self) -> (Vec<WindowNode>, Option<WindowNode>, SnapshotStats) {
        let mut stats = SnapshotStats::default();
        let nodes = collect_snapshot(self.backend, self.target_pid, &mut stats);
        let main = find_main_window(&nodes).cloned();
        (nodes, main, stats)
    }
}
