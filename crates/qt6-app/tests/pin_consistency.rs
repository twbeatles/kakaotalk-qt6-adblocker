//! E-01: 핀 3원소 일관성 검사.
//!
//! `profiles/beta-*.json`의 실행 파일 핀, `scripts/experimental/reflow-profile.json`의
//! EXE·Qt DLL 핀, 생성되는 `native/reflow/profile_pins.h`의 매크로가 같은 값을
//! 가리키는지 검사한다. 한쪽만 고치면 진단·실기 검증이 엉뚱한 기준으로
//! 거부하거나 통과하므로, 런타임 동작 변경 없이 테스트로 고정한다.

use std::collections::HashMap;
use std::path::PathBuf;

fn header_pins(header: &str) -> HashMap<String, String> {
    let mut pins = HashMap::new();
    for line in header.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("#define ") else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let (Some(name), Some(value)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !name.starts_with("PIN_") {
            continue;
        }
        pins.insert(name.to_string(), value.trim_matches('"').to_string());
    }
    pins
}

/// 런타임이 번들로 고정하는 프로파일 파일.
///
/// `profile.rs`의 `include_str!`에서 파일명을 읽으므로, 런타임 원천을
/// 교체하고 테스트 경로를 고치지 않으면 테스트가 실패한다 (ISSUE-026).
/// 경로 하드코딩이 두 곳에 있으면 교체 작업 때 조용히 무력화된다.
fn bundled_profile_path() -> PathBuf {
    let profile_rs = include_str!("../src/runtime/profile.rs");
    let marker = "include_str!(\"";
    let start = profile_rs
        .find(marker)
        .expect("bundled include_str! in profile.rs")
        + marker.len();
    let rest = &profile_rs[start..];
    let end = rest.find('"').expect("closing quote");
    let rel = &rest[..end];
    let file_name = rel.rsplit('/').next().expect("profile file name");
    assert!(
        rel.ends_with(&format!("profiles/{file_name}")),
        "unexpected profile source: {rel}"
    );
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../profiles")
        .join(file_name)
}

/// 세 원천의 핀 불일치를 사람이 읽을 수 있는 목록으로 돌려준다.
/// 비어 있으면 일치한다.
fn find_pin_mismatches(
    beta: &serde_json::Value,
    experimental: &serde_json::Value,
    pins: &HashMap<String, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    let beta_exe = beta["binary"]["sha256"].as_str().unwrap_or("");
    let beta_name = beta["binary"]["executable_name"].as_str().unwrap_or("");
    let exp_exe = experimental["sha256"].as_str().unwrap_or("");
    let exp_name = experimental["executable"].as_str().unwrap_or("");
    if beta_name != exp_name || beta_name.is_empty() {
        out.push(format!(
            "executable name: beta={beta_name} experimental={exp_name}"
        ));
    }
    if !beta_exe.eq_ignore_ascii_case(exp_exe) {
        out.push(format!(
            "exe sha256: beta={beta_exe} experimental={exp_exe}"
        ));
    }
    match pins.get("PIN_EXE_SHA256") {
        Some(header_exe) if header_exe.eq_ignore_ascii_case(beta_exe) => {}
        other => out.push(format!("PIN_EXE_SHA256: header={other:?} beta={beta_exe}")),
    }
    let dlls = experimental["qt_dll_sha256"].as_object();
    let expected = [
        ("Qt6Core.dll", "PIN_QT_CORE"),
        ("Qt6Gui.dll", "PIN_QT_GUI"),
        ("Qt6Qml.dll", "PIN_QT_QML"),
        ("Qt6Quick.dll", "PIN_QT_QUICK"),
    ];
    match dlls {
        Some(map) if map.len() == expected.len() => {}
        _ => out.push(format!(
            "qt_dll_sha256: expected {} entries",
            expected.len()
        )),
    }
    for (dll, macro_name) in expected {
        let from_profile = dlls.and_then(|m| m.get(dll)).and_then(|v| v.as_str());
        match (from_profile, pins.get(macro_name)) {
            (Some(profile_hash), Some(header_hash))
                if profile_hash.eq_ignore_ascii_case(header_hash)
                    && profile_hash.len() == 64
                    && profile_hash.chars().all(|c| c.is_ascii_hexdigit()) => {}
            _ => out.push(format!("{macro_name}: header and profile differ for {dll}")),
        }
    }
    // 오래된 핀 잔재가 헤더에 남으면 반드시 드러낸다.
    if pins.len() != expected.len() + 1 {
        out.push(format!(
            "profile_pins.h: expected {} PIN_* macros, found {}",
            expected.len() + 1,
            pins.len()
        ));
    }
    out
}

#[test]
fn exe_and_qt_dll_pins_agree_across_profile_sources() {
    let beta_path = bundled_profile_path();
    let beta_text = std::fs::read_to_string(&beta_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", beta_path.display()));
    let beta: serde_json::Value = serde_json::from_str(&beta_text).expect("beta profile parses");
    let experimental: serde_json::Value = serde_json::from_str(include_str!(
        "../../../scripts/experimental/reflow-profile.json"
    ))
    .expect("experimental profile parses");
    let pins = header_pins(include_str!("../../../native/reflow/profile_pins.h"));
    let mismatches = find_pin_mismatches(&beta, &experimental, &pins);
    assert!(mismatches.is_empty(), "pin mismatches: {mismatches:?}");
}

#[test]
fn tampered_header_pin_is_reported() {
    // 실제 헤더에서 1글자만 변조하면 정확히 해당 매크로 불일치로 보고된다
    // (나머지는 전사 오류 없이 실제 값 그대로 둔다).
    let real = include_str!("../../../native/reflow/profile_pins.h");
    let tampered = real.replacen("PIN_EXE_SHA256 \"3D9D", "PIN_EXE_SHA256 \"0D9D", 1);
    assert_ne!(tampered, real, "fixture must differ by one char");
    let experimental: serde_json::Value = serde_json::from_str(include_str!(
        "../../../scripts/experimental/reflow-profile.json"
    ))
    .expect("experimental profile parses");
    let beta: serde_json::Value =
        serde_json::from_str(include_str!("../../../profiles/beta-26.9.2.447.json"))
            .expect("beta profile parses");
    let mismatches = find_pin_mismatches(&beta, &experimental, &header_pins(&tampered));
    assert_eq!(mismatches.len(), 1, "mismatches: {mismatches:?}");
    assert!(
        mismatches[0].starts_with("PIN_EXE_SHA256"),
        "{mismatches:?}"
    );
}

#[test]
fn stale_extra_pin_macro_is_reported() {
    // 오래된 핀 잔재가 헤더에 남으면 매크로 수 검사에서 드러난다.
    let mut header = String::from(include_str!("../../../native/reflow/profile_pins.h"));
    header.push_str(
        "#define PIN_QT_OLD \"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\"\n",
    );
    let experimental: serde_json::Value = serde_json::from_str(include_str!(
        "../../../scripts/experimental/reflow-profile.json"
    ))
    .expect("experimental profile parses");
    let beta: serde_json::Value =
        serde_json::from_str(include_str!("../../../profiles/beta-26.9.2.447.json"))
            .expect("beta profile parses");
    let mismatches = find_pin_mismatches(&beta, &experimental, &header_pins(&header));
    assert!(
        mismatches.iter().any(|m| m.contains("PIN_*")),
        "mismatches: {mismatches:?}"
    );
}
