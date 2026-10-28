//! 윈도우 그래프: 부모·자식·소유자 링크를 통한 서브트리 탐색.
//!
//! 스냅샷은 PID 범위로 자른 평탄 목록이지만, 광고 증거(AdFit 자식 등)는
//! 서브트리 탐색으로 확인한다. 그래프는 스냅샷 시점의 불변 뷰이다.

use std::collections::HashMap;

use crate::model::WindowNode;

/// 알려진 광고 토큰 표. 서브트리 어디든 있으면 강한 증거.
pub const AD_TOKENS: &[&str] = &["AdFit NAS Advertisement"];

/// 호스트 프레임 후보 클래스 토큰 (참고용; 판정에는 직접 쓰지 않는다).
pub const HOST_FRAME_TOKENS: &[&str] = &["QWindowIcon"];

#[derive(Debug, Clone, Default)]
pub struct WindowGraph {
    nodes: HashMap<i64, WindowNode>,
    /// 부모 HWND → 자식 HWND 목록.
    children: HashMap<i64, Vec<i64>>,
    /// 소유자 HWND → 피소유 HWND 목록.
    owned: HashMap<i64, Vec<i64>>,
}

impl WindowGraph {
    /// 평탄 스냅샷 + 자식 링크(`WindowNode.children`)로 그래프를 만든다.
    /// 자식 HWND인데 노드 본문이 없으면 링크만 유지한다.
    pub fn build(nodes: &[WindowNode]) -> Self {
        let mut graph = Self::default();
        for node in nodes {
            graph.nodes.insert(node.hwnd, node.clone());
        }
        for node in nodes {
            if !node.children.is_empty() {
                graph
                    .children
                    .entry(node.hwnd)
                    .or_default()
                    .extend(node.children.iter().copied());
            }
            if node.parent != 0 {
                graph
                    .children
                    .entry(node.parent)
                    .or_default()
                    .push(node.hwnd);
            }
            if node.owner != 0 {
                graph.owned.entry(node.owner).or_default().push(node.hwnd);
            }
        }
        // 결정적 순서.
        for list in graph.children.values_mut().chain(graph.owned.values_mut()) {
            list.sort_unstable();
            list.dedup();
        }
        graph
    }

    pub fn get(&self, hwnd: i64) -> Option<&WindowNode> {
        self.nodes.get(&hwnd)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn children_of(&self, hwnd: i64) -> &[i64] {
        self.children.get(&hwnd).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn owned_by(&self, hwnd: i64) -> &[i64] {
        self.owned.get(&hwnd).map(Vec::as_slice).unwrap_or(&[])
    }

    /// 서브트리 전체(자식 링크 기준) HWND를 깊이 제한과 함께 열거한다.
    pub fn descendants(&self, hwnd: i64, max_depth: usize) -> Vec<i64> {
        let mut out = Vec::new();
        let mut stack = vec![(hwnd, 0)];
        let mut seen = std::collections::HashSet::new();
        seen.insert(hwnd);
        while let Some((cur, depth)) = stack.pop() {
            if depth >= max_depth {
                continue;
            }
            if let Some(kids) = self.children.get(&cur) {
                for kid in kids {
                    if seen.insert(*kid) {
                        out.push(*kid);
                        stack.push((*kid, depth + 1));
                    }
                }
            }
        }
        out
    }

    /// 서브트리 어딘가에 토큰 문자열을 포함한 제목이 있는지.
    /// 자식 본문이 스냅샷에 없으면 `None`(불완전)을 돌려준다.
    pub fn subtree_has_token(&self, hwnd: i64, token: &str, max_depth: usize) -> Option<bool> {
        if let Some(node) = self.get(hwnd) {
            if node.title.contains(token) {
                return Some(true);
            }
        }
        let mut incomplete = false;
        let mut stack = vec![(hwnd, 0)];
        let mut seen = std::collections::HashSet::new();
        seen.insert(hwnd);
        while let Some((cur, depth)) = stack.pop() {
            if depth >= max_depth {
                continue;
            }
            let kids: Vec<i64> = self.children_of(cur).to_vec();
            for kid in kids {
                if !seen.insert(kid) {
                    continue;
                }
                match self.get(kid) {
                    Some(node) => {
                        if node.title.contains(token) {
                            return Some(true);
                        }
                        stack.push((kid, depth + 1));
                    }
                    None => {
                        // 링크는 있는데 본문이 없다: 불완전 관찰.
                        incomplete = true;
                    }
                }
            }
        }
        if incomplete {
            None
        } else {
            Some(false)
        }
    }

    /// 서브트리에 알려진 광고 토큰이 하나라도 있는지.
    pub fn subtree_has_ad_token(&self, hwnd: i64, max_depth: usize) -> Option<bool> {
        for token in AD_TOKENS {
            match self.subtree_has_token(hwnd, token, max_depth) {
                Some(true) => return Some(true),
                None => return None,
                Some(false) => {}
            }
        }
        Some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rect;

    fn node(hwnd: i64, title: &str, parent: i64, children: Vec<i64>) -> WindowNode {
        WindowNode {
            hwnd,
            pid: 1,
            class_name: "Qt6103QWindowIcon".to_string(),
            title: title.to_string(),
            visible: true,
            rect: Rect {
                left: 0,
                top: 0,
                right: 10,
                bottom: 10,
            },
            style: 0,
            ex_style: 0,
            owner: 0,
            parent,
            children,
            has_adfit_child: None,
        }
    }

    #[test]
    fn descendants_and_token_search() {
        let nodes = vec![
            node(1, "root", 0, vec![2]),
            node(2, "AdFit NAS Advertisement", 1, vec![]),
            node(3, "other", 0, vec![]),
        ];
        let g = WindowGraph::build(&nodes);
        assert_eq!(g.len(), 3);
        assert_eq!(g.descendants(1, 4), vec![2]);
        assert_eq!(g.subtree_has_ad_token(1, 4), Some(true));
        assert_eq!(g.subtree_has_ad_token(3, 4), Some(false));
    }

    #[test]
    fn missing_child_body_is_incomplete() {
        let nodes = vec![node(1, "root", 0, vec![99])];
        let g = WindowGraph::build(&nodes);
        assert_eq!(g.subtree_has_ad_token(1, 4), None);
    }

    #[test]
    fn cycles_do_not_hang() {
        let nodes = vec![node(1, "a", 0, vec![2]), node(2, "b", 0, vec![1])];
        let g = WindowGraph::build(&nodes);
        let _ = g.descendants(1, 8);
        assert_eq!(g.subtree_has_ad_token(1, 8), Some(false));
    }
}
