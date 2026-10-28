//! Fake 후면 기반 스냅샷 수집 테스트 (CI에서도 Win32 없이 동작).

use qt6_core::{Rect, WindowNode};
use qt6_win32::{FakeWin32, SnapshotBuilder, Win32Backend};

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
