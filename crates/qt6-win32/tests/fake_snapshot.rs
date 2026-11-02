//! Fake 후면 기반 스냅샷 수집 테스트 (CI에서도 Win32 없이 동작).

use std::collections::HashMap;

use qt6_core::{Rect, WindowNode};
use qt6_win32::{FakeWin32, MAX_TOP_WINDOWS, SnapshotBuilder, Win32Backend, Win32Error};

fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

fn fixture_backend() -> FakeWin32 {
    let mut fake = FakeWin32::new();
    fake.add_window(
        WindowNode {
            hwnd: 134160,
            pid: 5708,
            class_name: "Qt6103QWindowIcon".to_string(),
            title: "카카오톡".to_string(),
            visible: true,
            rect: rect(1269, 0, 1925, 1039),
            style: 0x96C7_0000,
            ex_style: 0x100,
            owner: 0,
            parent: 0,
            children: vec![],
            has_adfit_child: Some(false),
        },
        vec![],
    );
    fake.add_window(
        WindowNode {
            hwnd: 199652,
            pid: 5708,
            class_name: "Qt6103QWindowIcon".to_string(),
            title: "KakaoTalkUI".to_string(),
            visible: true,
            rect: rect(1277, 906, 1917, 1031),
            style: 0x9600_0000,
            ex_style: 0x0800_0000,
            owner: 134160,
            parent: 0,
            children: vec![0x20C20],
            has_adfit_child: Some(false), // 수집 단계에서 덮어쓴다
        },
        vec![(0x1600C0, "AdFit NAS Advertisement".to_string())],
    );
    // 타깃 PID가 아닌 다른 앱 창: 수집에서 제외되어야 한다.
    fake.add_window(
        WindowNode {
            hwnd: 589854,
            pid: 820,
            class_name: "Qt690QWindowIcon".to_string(),
            title: "AMD Install Manager".to_string(),
            visible: true,
            rect: rect(880, 436, 1744, 1016),
            style: 0x96C7_0000,
            ex_style: 0x100,
            owner: 0,
            parent: 0,
            children: vec![],
            has_adfit_child: Some(false),
        },
        vec![],
    );
    fake
}

#[test]
fn snapshot_keeps_only_target_pid_and_detects_adfit() {
    let fake = fixture_backend();
    let builder = SnapshotBuilder::new(&fake, 5708);
    let (nodes, main, stats) = builder.build();
    assert_eq!(nodes.len(), 2, "target pid windows only");
    assert_eq!(stats.top_kept, 2);
    let banner = nodes.iter().find(|n| n.hwnd == 199652).unwrap();
    assert_eq!(banner.has_adfit_child, Some(true));
    let main = main.expect("main window must be found");
    assert_eq!(main.title, "카카오톡");
}

#[test]
fn hide_and_restore_roundtrip_on_fake() {
    let mut fake = fixture_backend();
    assert!(fake.window_detail(199652).unwrap().visible);
    fake.hide_window(199652).unwrap();
    assert!(!fake.window_detail(199652).unwrap().visible);
    assert_eq!(fake.hide_calls, 1);
    fake.show_window_noactivate(199652).unwrap();
    assert!(fake.window_detail(199652).unwrap().visible);
}

/// 열거 순서를 고정하는 stub 후면: 타깃이 아닌 창 수백 개가 먼저 열거되고
/// 타깃 창 2개가 맨 뒤에 온다. 전역 truncate(512) 후 PID 필터 순서에서는
/// 타깃이 통째로 잘려 탐지 누락(미차단)이 됐다.
struct OrderedBackend {
    order: Vec<i64>,
    nodes: HashMap<i64, WindowNode>,
    tokens: HashMap<i64, bool>,
}

impl OrderedBackend {
    fn target_node(hwnd: i64, title: &str, owner: i64) -> WindowNode {
        WindowNode {
            hwnd,
            pid: 5708,
            class_name: "Qt6103QWindowIcon".to_string(),
            title: title.to_string(),
            visible: true,
            rect: rect(1277, 906, 1917, 1031),
            style: 0x9600_0000,
            ex_style: 0x0800_0000,
            owner,
            parent: 0,
            children: vec![],
            has_adfit_child: Some(false),
        }
    }
}

impl Win32Backend for OrderedBackend {
    fn enum_top_windows(&self) -> Vec<i64> {
        self.order.clone()
    }

    fn window_detail(&self, hwnd: i64) -> Option<WindowNode> {
        self.nodes.get(&hwnd).cloned()
    }

    fn child_windows(&self, _hwnd: i64) -> Vec<i64> {
        vec![]
    }

    fn subtree_has_token(&self, hwnd: i64, _token: &str, _max_depth: usize) -> Option<bool> {
        self.tokens.get(&hwnd).copied()
    }

    fn hide_window(&mut self, _hwnd: i64) -> Result<(), Win32Error> {
        Ok(())
    }

    fn show_window_noactivate(&mut self, _hwnd: i64) -> Result<(), Win32Error> {
        Ok(())
    }

    fn is_window(&self, hwnd: i64) -> bool {
        self.nodes.contains_key(&hwnd)
    }

    fn window_pid(&self, hwnd: i64) -> Option<u32> {
        self.nodes.get(&hwnd).map(|n| n.pid)
    }
}

#[test]
fn snapshot_keeps_target_windows_despite_many_foreign_windows_first() {
    // 타깃이 아닌 창 600개가 먼저 열거되고 타깃 2개가 뒤에 온다.
    let mut backend = OrderedBackend {
        order: Vec::new(),
        nodes: HashMap::new(),
        tokens: HashMap::new(),
    };
    for hwnd in 1..=600 {
        backend.order.push(hwnd);
        backend.nodes.insert(
            hwnd,
            WindowNode {
                hwnd,
                pid: 9999,
                class_name: "OtherApp".to_string(),
                title: "Other App".to_string(),
                visible: true,
                rect: rect(0, 0, 100, 100),
                style: 0,
                ex_style: 0,
                owner: 0,
                parent: 0,
                children: vec![],
                has_adfit_child: Some(false),
            },
        );
        backend.tokens.insert(hwnd, false);
    }
    backend.order.push(100_001);
    backend.order.push(100_002);
    backend
        .nodes
        .insert(100_001, OrderedBackend::target_node(100_001, "카카오톡", 0));
    backend.nodes.insert(
        100_002,
        OrderedBackend::target_node(100_002, "KakaoTalkUI", 100_001),
    );
    backend.tokens.insert(100_001, false);
    backend.tokens.insert(100_002, true);

    let builder = SnapshotBuilder::new(&backend, 5708);
    let (nodes, main, stats) = builder.build();
    assert_eq!(nodes.len(), 2, "뒤쪽 타깃 창이 잘리면 광고 탐지 누락이다");
    assert_eq!(stats.top_kept, 2);
    assert_eq!(stats.incomplete, 0, "타깃 외 창 스킵은 불완전이 아니다");
    let banner = nodes
        .iter()
        .find(|n| n.hwnd == 100_002)
        .expect("banner kept");
    assert_eq!(banner.has_adfit_child, Some(true));
    assert!(main.is_some());
}

#[test]
fn snapshot_caps_target_windows_and_reports_incomplete() {
    // 타깃 자체가 상한을 넘으면 초과분은 버리되 incomplete으로 보고해
    // 게이트가 fail-closed로 동작한다.
    let mut fake = FakeWin32::new();
    for i in 0..(MAX_TOP_WINDOWS + 8) {
        let hwnd = 200_000 + i as i64;
        fake.add_window(
            WindowNode {
                hwnd,
                pid: 5708,
                class_name: "Qt6103QWindowIcon".to_string(),
                title: format!("target-{i}"),
                visible: true,
                rect: rect(0, 0, 100, 100),
                style: 0,
                ex_style: 0,
                owner: 0,
                parent: 0,
                children: vec![],
                has_adfit_child: Some(false),
            },
            vec![],
        );
    }
    let builder = SnapshotBuilder::new(&fake, 5708);
    let (nodes, _, stats) = builder.build();
    assert_eq!(nodes.len(), MAX_TOP_WINDOWS);
    assert_eq!(stats.top_kept, MAX_TOP_WINDOWS);
    assert_eq!(stats.incomplete, 8, "상한 초과분은 불완전으로 보고한다");
}

#[test]
fn gone_window_is_incomplete_not_panic() {
    let mut fake = fixture_backend();
    fake.mark_gone(199652);
    let builder = SnapshotBuilder::new(&fake, 5708);
    let (nodes, main, _) = builder.build();
    // 파괴된 창은 열거에서 사라진다 (실제 EnumWindows와 동일).
    assert_eq!(nodes.len(), 1);
    assert!(nodes.iter().all(|n| n.hwnd != 199652));
    assert!(main.is_some());
}
