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
        if title == k {
            return title.to_string();
        }
    }
    "***".to_string()
}

pub fn poll_rounds(cli: &Cli) -> u32 {
    cli.rounds.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser as _;

    fn cli_of(args: &[&str]) -> Cli {
        let mut full = vec!["prog"];
        full.extend_from_slice(args);
        Cli::try_parse_from(full).unwrap()
    }

    #[test]
    fn redact_keeps_diagnostic_titles_masks_the_rest() {
        // 진단 식별자는 완전일치만 살리고 나머지는 감춘다 (I13).
        for keep in [
            "카카오톡",
            "KakaoTalkUI",
            "AdFit NAS Advertisement",
            "Chrome Legacy Window",
            "Chrome_WidgetWin",
        ] {
            assert_eq!(mask_title(keep, true), keep, "{keep}");
            let title = format!("prefix {keep} suffix");
            assert_eq!(mask_title(&title, true), "***", "{keep}");
        }
        assert_eq!(mask_title("카카오톡 - 홍길동", true), "***");
        assert_eq!(mask_title("친구 목록", true), "***");
        assert_eq!(mask_title("", true), "***");
        // 마스킹 해제면 그대로 돌려준다.
        assert_eq!(mask_title("친구 목록", false), "친구 목록");
    }

    #[test]
    fn effective_redact_requires_flag_without_override() {
        assert!(effective_redact(&cli_of(&[])), "redact defaults on");
        assert!(!effective_redact(&cli_of(&["--no-redact"])));
    }

    #[test]
    fn poll_rounds_floor_is_one() {
        assert_eq!(poll_rounds(&cli_of(&[])), 1);
        assert_eq!(poll_rounds(&cli_of(&["--rounds", "0"])), 1);
        assert_eq!(poll_rounds(&cli_of(&["--rounds", "5"])), 5);
    }
}
