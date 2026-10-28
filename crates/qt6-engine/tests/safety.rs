//! 안전 게이트·저널·엔진 통합 테스트 (Fake 후면).

use qt6_core::{BottomBannerRule, LayoutProfile, Rect, WindowNode};
use qt6_engine::{
    decide, Engine, GateContext, GateVerdict, ProcessInfo, RestoreStatus, TargetVerifier,
};
use qt6_win32::{FakeWin32, Win32Backend};

fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

const PROFILE_JSON: &str = include_str!("../../../profiles/beta-26.9.2.447.json");

fn verifier() -> TargetVerifier {
    let p = LayoutProfile::parse_json(PROFILE_JSON).expect("profile parses");
    TargetVerifier::new(p)
}

fn banner() -> WindowNode {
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
        children: vec![],
        has_adfit_child: Some(true),
    }
}

fn main_win() -> WindowNode {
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
    }
}

fn backend_with_banner() -> FakeWin32 {
    let mut f = FakeWin32::new();
    f.add_window(main_win(), vec![]);
    f.add_window(banner(), vec![(1, "AdFit NAS Advertisement".to_string())]);
    f
}

#[test]
fn shadow_never_mutates() {
    let mut engine = Engine::new();
    let fake = backend_with_banner();
    let rows = engine.shadow(&fake, 5708, true);
    assert!(rows.iter().all(|r| r.mutations == 0));
    assert_eq!(fake.hide_calls, 0, "shadow must not call hide");
}

#[test]
fn gate_matrix() {
    use qt6_core::Decision;
    // 섀도우 → 거부.
    assert_eq!(
        decide(
            Decision::ConfirmedAd(1),
            &GateContext {
                apply_flag: false,
                is_shadow: true,
                build_verified: true,
                pid_verified: true,
                ..Default::default()
            }
        ),
        GateVerdict::Deny("DefaultReadOnly")
    );
    // 미검증 빌드 → 거부.
    assert_eq!(
        decide(
            Decision::ConfirmedAd(1),
            &GateContext {
                apply_flag: true,
                build_verified: false,
                pid_verified: true,
                ..Default::default()
            }
        ),
        GateVerdict::Deny("UnknownBuildNoTouch")
    );
    // PID 불일치 → 거부.
    assert_eq!(
        decide(
            Decision::ConfirmedAd(1),
            &GateContext {
                apply_flag: true,
                build_verified: true,
                pid_verified: false,
                ..Default::default()
            }
        ),
        GateVerdict::Deny("ProcessBoundary")
    );
    // 정상 UI → 거부.
    assert_eq!(
        decide(
            Decision::Ignore,
            &GateContext {
                apply_flag: true,
                build_verified: true,
                pid_verified: true,
                ..Default::default()
            }
        ),
        GateVerdict::Deny("NormalViewNoTouch")
    );
    // 확인된 광고 + 전부 통과 → 허용.
    assert_eq!(
        decide(
            Decision::ConfirmedAd(9),
            &GateContext {
                apply_flag: true,
                build_verified: true,
                pid_verified: true,
                ..Default::default()
            }
        ),
        GateVerdict::Allow(9)
    );
}

#[test]
fn apply_hides_only_banner_and_restores() {
    let mut engine = Engine::new();
    let mut fake = backend_with_banner();
    let out = engine.apply(&mut fake, 5708, 12345, true);
    assert_eq!(out.hidden, vec![199652]);
    assert_eq!(out.mutations, 1);
    assert!(fake.is_hidden(199652));
    // 메인 창은 절대 숨겨지지 않는다.
    assert!(!fake.is_hidden(134160));

    // 복원: 소유권 일치 시 Restored.
    let records = engine.restore(&mut fake, 5708, 12345);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].status, RestoreStatus::Restored);
    assert!(!fake.is_hidden(199652));
}

#[test]
fn apply_idempotent_first_snapshot_kept() {
    let mut engine = Engine::new();
    let mut fake = backend_with_banner();
    let _ = engine.apply(&mut fake, 5708, 12345, true);
    let _ = engine.apply(&mut fake, 5708, 12345, true);
    // 저널은 중복 기록하지 않는다 (R06).
    assert_eq!(engine.journal.len(), 1);
}

#[test]
fn restore_refuses_reused_handle() {
    let mut engine = Engine::new();
    let mut fake = backend_with_banner();
    let _ = engine.apply(&mut fake, 5708, 12345, true);
    // 프로세스 재시작(생성시각 변경) 후 복원 → NotOwned.
    let records = engine.restore(&mut fake, 5708, 99999);
    assert_eq!(records[0].status, RestoreStatus::NotOwned);
}

#[test]
fn invisible_banner_is_skipped_not_rehidden() {
    // 실측: 최소화된 메인 창의 광고 팝업은 이미 숨겨져 있다.
    // 숨길 이유가 없고 복원 시 SHOWNA로 보이게 만들면 안 된다.
    let mut engine = Engine::new();
    let mut fake = backend_with_banner();
    fake.hide_window(199652).unwrap();
    assert_eq!(fake.hide_calls, 1);
    let out = engine.apply(&mut fake, 5708, 12345, true);
    assert!(out.hidden.is_empty());
    assert_eq!(out.mutations, 0);
    assert!(out
        .denied
        .iter()
        .any(|(h, r)| *h == 199652 && r == "AlreadyHidden"));
    assert_eq!(fake.hide_calls, 1, "no additional hide call");
    assert!(engine.journal.is_empty());
}

#[test]
fn restore_leaves_previously_hidden_window_alone() {
    use qt6_engine::RestoreJournal;
    let mut fake = backend_with_banner();
    fake.hide_window(199652).unwrap();
    let mut journal = RestoreJournal::new();
    journal.record_hide(199652, 5708, 12345, "Qt6103QWindowIcon", false, 1);
    let records = journal.restore_all(&mut fake, 5708, 12345);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].status, RestoreStatus::Restored);
    assert_eq!(
        fake.show_calls, 0,
        "must not SHOWNA a window the app had hidden"
    );
    assert!(fake.is_hidden(199652));
}

#[test]
fn unknown_pid_collects_nothing() {
    // U-case: 스냅샷이 타깃 PID 범위로 잘리므로 미지의 프로세스는 손대지 않는다.
    let mut engine = Engine::new();
    let mut fake = backend_with_banner();
    let out = engine.apply(&mut fake, 9999, 12345, true);
    assert!(out.hidden.is_empty());
    assert_eq!(out.mutations, 0);
    assert_eq!(fake.hide_calls, 0);
}

fn beta_rule() -> BottomBannerRule {
    BottomBannerRule {
        strategy: "hide_owned_popup".to_string(),
        target_class_pattern: "^Qt6.*QWindowIcon$".to_string(),
        owner_class_pattern: "^Qt6.*QWindowIcon$".to_string(),
        owner_title: "카카오톡".to_string(),
        window_title: "KakaoTalkUI".to_string(),
        required_ex_style_mask: 134217728,
        expected_height_range: (110, 140),
        child_ad_token: "AdFit NAS Advertisement".to_string(),
        action: "ShowWindowHide".to_string(),
    }
}

#[test]
fn profile_rule_confirms_matching_banner() {
    let mut engine = Engine::new();
    engine.profile_rule = Some(beta_rule());
    let mut fake = backend_with_banner();
    let out = engine.apply(&mut fake, 5708, 12345, true);
    assert_eq!(out.hidden, vec![199652]);
}

#[test]
fn profile_rule_rejects_title_mismatch() {
    let mut engine = Engine::new();
    let mut rule = beta_rule();
    rule.window_title = "다른제목".to_string();
    engine.profile_rule = Some(rule);
    let mut fake = backend_with_banner();
    let out = engine.apply(&mut fake, 5708, 12345, true);
    assert!(out.hidden.is_empty());
    assert_eq!(fake.hide_calls, 0);
}

#[test]
fn unverified_build_blocks_apply() {
    let mut engine = Engine::new();
    let mut fake = backend_with_banner();
    let out = engine.apply(&mut fake, 5708, 12345, false);
    assert!(out.hidden.is_empty());
    assert_eq!(out.mutations, 0);
    assert_eq!(fake.hide_calls, 0);
}

#[test]
fn verifier_accepts_profile_binary_rejects_drift() {
    let v = verifier();
    let info = ProcessInfo {
        pid: 5708,
        exe_path: "C:\\Apps\\Kakao\\KakaoTalkUI.exe".to_string(),
        process_start: 999,
    };
    let sha = "3D9DC1F71D93920E872FBE4F4A0DB0028A9C8FF489C06F1F0EB837A83BB317C9";
    let tp = "78957C119943F858427D3819A212A73CCA068923";
    let ok = v.verify(&info, sha, Some(tp), Some("26.9.2.447"));
    assert!(ok.is_ok());
    // 해시 불일치 → Unverified.
    assert!(v
        .verify(&info, &"0".repeat(64), Some(tp), Some("26.9.2.447"))
        .is_err());
    // 서명 지문 불일치 → Unverified.
    assert!(v
        .verify(&info, sha, Some("00"), Some("26.9.2.447"))
        .is_err());
    // 버전 드리프트 → Unverified.
    assert!(v.verify(&info, sha, Some(tp), Some("99.0.0.0")).is_err());
}

#[test]
fn profile_parses_and_rejects_bad_schema() {
    assert!(LayoutProfile::parse_json(PROFILE_JSON).is_ok());
    let bad = PROFILE_JSON.replace("\"schema_version\": 1", "\"schema_version\": 2");
    assert!(LayoutProfile::parse_json(&bad).is_err());
}
