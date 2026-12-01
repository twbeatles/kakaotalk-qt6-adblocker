//! 타깃 점검 명령 (SRP: 버전·서명 요약 출력만 담당).

use qt6_core::LayoutProfile;

use crate::cli::Cli;
use crate::runtime::discover_target_pid;

pub fn run_inspect(profile: &LayoutProfile, cli: &Cli) {
    let pid = discover_target_pid();
    #[cfg(windows)]
    let verification = pid.map(|p| crate::runtime::inspect_build(profile, p));
    #[cfg(not(windows))]
    let verification: Option<serde_json::Value> = None;
    if cli.json {
        println!(
            "{}",
            serde_json::json!({
                "profile_id": profile.profile_id,
                "channel": profile.channel,
                "expected_exe": profile.binary.executable_name,
                "expected_version": profile.binary.product_version,
                "expected_sha256": profile.binary.sha256,
                "target_pid": pid,
                "verification": verification,
                "note": "no PII collected",
            })
        );
        return;
    }
    println!("profile: {}", profile.profile_id);
    println!(
        "target: {} {}",
        profile.binary.executable_name, profile.binary.product_version
    );
    match pid {
        Some(p) => {
            println!("target_pid: {p}");
            match &verification {
                Some(v) => println!(
                    "build: exe={} hash_match={} signature_valid={} verified={} signer={} sha256={}",
                    v["exe_file_name"],
                    v["hash_match"],
                    v["signature_valid"],
                    v["verified"],
                    v["signer"],
                    v["observed_sha256"],
                ),
                None => println!("build: unavailable on this platform"),
            }
        }
        None => println!("target_pid: NOT_FOUND (KakaoTalkUI.exe not running?)"),
    }
}
