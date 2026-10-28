//! 모드 판정 정책 (SRP: 기본 모드·진단 모드 라우팅 전담).
//!
//! OCP: 새 플래그 추가 시 이 모듈의 술어만 확장하면 된다.
//! `main.rs`의 분기 순서는 바꾸지 않는다.

use super::args::Cli;

/// 모드 플래그가 하나도 없는 순수 기본 호출인지.
pub fn is_bare_default(cli: &Cli) -> bool {
    !(cli.self_check
        || cli.register_startup
        || cli.unregister_startup
        || cli.startup_status
        || cli.check_update
        || cli.update
        || cli.inspect
        || cli.dump_tree
        || cli.restore_and_exit
        || cli.off
        || cli.shadow
        || cli.watch
        || cli.apply
        || cli.tray)
        && !cli.stop
}

pub fn normalize_default_mode(cli: &mut Cli) {
    if has_diagnostic_or_control_mode(cli) {
        return;
    }
    if is_bare_default(cli) {
        cli.watch = true;
        cli.apply = true;
    }
    if (cli.watch || cli.tray) && !cli.shadow {
        cli.apply = true;
    }
}

pub fn has_diagnostic_or_control_mode(cli: &Cli) -> bool {
    cli.self_check
        || cli.inspect
        || cli.dump_tree
        || cli.off
        || cli.restore_and_exit
        || cli.stop
        || cli.check_update
        || cli.update
        || cli.register_startup
        || cli.unregister_startup
        || cli.startup_status
}

/// 트레이 상주 감시 진입 여부.
///
/// - `--tray`: 항상 상주 (콘솔이 있어도 떼고 상주한다).
/// - 콘솔 없음 + 모드 미지정(더블클릭·시작프로그램): 상주.
///   출력할 곳이 없으므로 1회성 shadow로 플래시 종료하지 않는다.
/// - 그 외: 기존 동작 유지 (콘솔 one-shot 진단·적용, 콘솔 watch 등).
pub fn should_enter_tray(has_console: bool, cli: &Cli) -> bool {
    !has_diagnostic_or_control_mode(cli) && (cli.tray || (!has_console && is_bare_default(cli)))
}

#[cfg(test)]
mod tests {
    use super::{is_bare_default, normalize_default_mode, should_enter_tray};
    use clap::Parser as _;

    fn cli_of(args: &[&str]) -> super::Cli {
        let mut full = vec!["prog"];
        full.extend_from_slice(args);
        super::Cli::try_parse_from(full).unwrap()
    }

    #[test]
    fn tray_routing_defaults() {
        let bare = cli_of(&[]);
        assert!(is_bare_default(&bare));
        // 더블클릭·시작프로그램(무콘솔) → 상주.
        assert!(should_enter_tray(false, &bare));
        // 터미널 기본 호출 → 기존 1회성 shadow 유지.
        assert!(!should_enter_tray(true, &bare));
        // --tray는 콘솔 유무와 무관하게 상주.
        let tray = cli_of(&["--tray"]);
        assert!(!is_bare_default(&tray));
        assert!(should_enter_tray(true, &tray));
        assert!(should_enter_tray(false, &tray));
        // 명시적 콘솔 watch는 상주로 가로채지 않는다.
        let watch = cli_of(&["--watch"]);
        assert!(!is_bare_default(&watch));
        assert!(!should_enter_tray(true, &watch));
        // 명시적 one-shot은 무콘솔에서도 유지된다.
        let apply = cli_of(&["--apply"]);
        assert!(!should_enter_tray(false, &apply));
        let shadow = cli_of(&["--shadow"]);
        assert!(!should_enter_tray(false, &shadow));
    }

    #[test]
    fn default_launch_applies_layout_but_diagnostics_stay_read_only() {
        for args in [&[][..], &["--tray"][..], &["--watch"][..]] {
            let mut cli = cli_of(args);
            normalize_default_mode(&mut cli);
            assert!(cli.apply);
            assert!(cli.watch || cli.tray);
            assert!(!cli.no_reflow);
        }
        for args in [
            &["--shadow"][..],
            &["--tray", "--shadow"][..],
            &["--watch", "--shadow"][..],
            &["--inspect"][..],
            &["--dump-tree"][..],
            &["--self-check"][..],
            &["--stop"][..],
            &["--inspect", "--tray"][..],
            &["--dump-tree", "--watch"][..],
            &["--self-check", "--tray"][..],
        ] {
            let mut cli = cli_of(args);
            normalize_default_mode(&mut cli);
            assert!(!cli.apply, "{args:?} must not start mutations");
        }
        assert!(super::Cli::try_parse_from(["prog", "--apply", "--shadow"]).is_err());
        let mut legacy = cli_of(&["--no-reflow"]);
        normalize_default_mode(&mut legacy);
        assert!(legacy.watch && legacy.apply && legacy.no_reflow);
    }
}
