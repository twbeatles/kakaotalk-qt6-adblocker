//! 출력 정제 정책 (SRP: 제목 마스킹·라운드 수만 담당).

use crate::cli::Cli;

pub fn effective_redact(cli: &Cli) -> bool {
    cli.redact && !cli.no_redact
}

pub fn mask_title(title: &str, redact: bool) -> String {
    if !redact {
        return title.to_string();
    }
    const KEEP: [&str; 5] = [
        "카카오톡",
        "KakaoTalkUI",
        "AdFit NAS Advertisement",
        "Chrome Legacy Window",
        "Chrome_WidgetWin",
    ];
    for k in KEEP {
        if title.contains(k) {
            return title.to_string();
        }
    }
    "***".to_string()
}

pub fn poll_rounds(cli: &Cli) -> u32 {
    cli.rounds.max(1)
}
