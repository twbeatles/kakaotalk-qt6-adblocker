#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! CLI 진입점 (얇은 컴포지션 루트, DIP).
//!
//! SOLID 배치:
//! - 입력 정의·모드 정책 → [`cli`]
//! - 콘솔·인스턴스·타깃·정제·중단 등 런타임 수단 → [`runtime`]
//! - 실제 동작 → [`commands`] (명령별 단일 책임)
//!
//! 이 파일은 파싱·프로파일 로딩·분기에만 관여하고,
//! 어떤 명령의 내부도 직접 수행하지 않는다.
//!
//! 종료 코드: 0=정상, 2=지원 외 OS, 3=미검증 빌드, 4=관찰 오류,
//! 5=복원 실패, 6=권한·타깃 검증 실패.

mod cli;
mod commands;
mod runtime;

use clap::Parser;

use cli::{normalize_default_mode, should_enter_tray, Cli};
use runtime::{ensure_console, exit_code_for, guard_single_instance, load_profile};

fn main() {
    // 셀프 업데이트 교체 직후 헬퍼의 준비 handshake에 응답한다.
    // 평소 실행에는 환경변수가 없으므로 즉시 false로 복귀한다.
    // 응답에는 3초 체류가 포함된다 (헬퍼의 250ms 생존 확인용).
    let _ = qt6_updater::signal_update_readiness_if_requested();
    let mut cli = Cli::parse();
    normalize_default_mode(&mut cli);

    if cli.stop {
        commands::run_stop();
        return;
    }

    if cli.self_check {
        commands::run_self_check(&cli);
        return;
    }

    if cli.register_startup || cli.unregister_startup || cli.startup_status {
        commands::run_startup(&cli);
        return;
    }

    if cli.check_update {
        commands::run_check_update(&cli);
        return;
    }

    if cli.update {
        commands::run_update(&cli);
        return;
    }

    let profile = match load_profile(cli.profile.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            exit_code_for(4);
        }
    };

    #[cfg(windows)]
    {
        // 콘솔 없는 GUI 실행(더블클릭·시작프로그램)은 출력할 곳이 없으므로
        // 1회성 shadow로 플래시 종료하지 않고 트레이 상주 감시로 진입한다.
        if should_enter_tray(ensure_console(), &cli) {
            commands::run_watch(&profile, &cli);
            return;
        }
    }

    if cli.inspect {
        commands::run_inspect(&profile, &cli);
        return;
    }

    if cli.dump_tree {
        commands::run_dump_tree(&profile, &cli);
        return;
    }

    if cli.restore_and_exit || cli.off {
        // 저널 읽기·쓰기 직렬화: 상주 --watch·--apply와 동시에 실행되면
        // 저널이 last-writer-wins로 유실되므로 단일 인스턴스로 막는다.
        // --watch 실행 중이면 먼저 종료해야 한다 (종료 시 자체 복원 수행).
        guard_single_instance();
        commands::run_restore(&profile, &cli, cli.restore_and_exit);
        return;
    }

    if cli.shadow && !cli.watch && !cli.tray {
        commands::run_shadow(&profile, &cli);
        return;
    }

    if cli.watch {
        commands::run_watch(&profile, &cli);
        return;
    }

    if cli.apply {
        guard_single_instance();
        commands::run_apply(&profile, &cli);
        return;
    }

    // 명시적 진단 옵션만 있는 경우의 관찰 폴백.
    commands::run_shadow(&profile, &cli);
}
