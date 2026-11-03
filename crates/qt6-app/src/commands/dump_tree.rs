//! 창 트리 덤프 명령 (SRP: 관찰 스냅샷 출력만 담당).

use qt6_core::LayoutProfile;

use crate::cli::Cli;
use crate::runtime::{discover_target_pid, effective_redact, exit_code_for, mask_title};

pub fn run_dump_tree(profile: &LayoutProfile, cli: &Cli) {
    #[cfg(not(windows))]
    {
        let _ = profile;
        eprintln!("error: dump-tree requires Windows (Win32)");
        exit_code_for(2);
    }
    #[cfg(windows)]
    {
        use qt6_win32::{RealWin32, SnapshotBuilder};
        let Some(pid) = discover_target_pid() else {
            eprintln!("error: KakaoTalkUI.exe not running");
            exit_code_for(6);
        };
        let backend = RealWin32::new();
        let builder = SnapshotBuilder::new(&backend, pid)
            .with_ad_token(&profile.rules.bottom_banner.child_ad_token);
        let (nodes, main, stats) = builder.build();
        let tree: Vec<_> = nodes
            .iter()
            .map(|n| {
                serde_json::json!({
                    "hwnd": n.hwnd,
                    "pid": n.pid,
                    "class": n.class_name,
                    "title": mask_title(&n.title, effective_redact(cli)),
                    "visible": n.visible,
                    "rect": n.rect,
                    "owner": n.owner,
                    "ex_style": format!("{:#X}", n.ex_style),
                    "has_adfit_child": n.has_adfit_child,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "profile_id": profile.profile_id,
                "target_pid": pid,
                "main_hwnd": main.map(|m| m.hwnd),
                "stats": {"top_seen": stats.top_seen, "top_kept": stats.top_kept, "incomplete": stats.incomplete},
                "windows": tree,
            })
        );
    }
}
