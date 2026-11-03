//! 순수 판정 단위 테스트 (합성 픽스처, 오라클과 별도).

use qt6_core::{
    LayoutProfile, Rect, WindowNode, class_is_qt_window, evaluate_snapshot,
    evaluate_uia_only_element, evaluate_window, find_main_window, model::Decision, pattern_matches,
};

fn minimal_profile_json(schema_version: i64, sha256: &str) -> String {
    format!(
        r#"{{
        "schema_version": {schema_version},
        "profile_id": "test-profile",
        "channel": "test",
        "binary": {{
            "executable_name": "KakaoTalkUI.exe",
            "product_version": "0.0.0.0",
            "sha256": "{sha256}",
            "signer_thumbprint": ""
        }},
        "rules": {{
            "bottom_banner": {{
                "strategy": "hide_owned_popup",
                "target_class_pattern": "^Qt6.*QWindowIcon$",
                "owner_class_pattern": "^Qt6.*QWindowIcon$",
                "owner_title": "x",
                "window_title": "y",
                "required_ex_style_mask": 0,
                "expected_height_range": [110, 140],
                "child_ad_token": "AdFit NAS Advertisement",
                "action": "ShowWindowHide"
            }}
        }}
    }}"#
    )
}

fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

fn main_window() -> WindowNode {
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

fn banner(hwnd: i64) -> WindowNode {
    WindowNode {
        hwnd,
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

#[test]
fn positive_banner_confirmed() {
    let main = main_window();
    let ad = banner(199652);
    assert_eq!(
        evaluate_window(&ad, Some(&main)),
        Decision::ConfirmedAd(199652)
    );
}

#[test]
fn main_window_never_hidden() {
    let main = main_window();
    assert_eq!(evaluate_window(&main, None), Decision::Ignore);
    // 메인 창을 main 컨텍스트로 줘도 보호된다.
    let m2 = main.clone();
    assert_eq!(evaluate_window(&main, Some(&m2)), Decision::Ignore);
}

#[test]
fn chat_text_with_ad_word_is_ignored() {
    // N07 변형: 정상 채팅에 '광고' 텍스트가 있어도 owner==0이면 무시.
    let main = main_window();
    let chat = WindowNode {
        hwnd: 777,
        pid: 5708,
        class_name: "Qt6103QWindowIcon".to_string(),
        title: "광고 얘기하는 친구".to_string(),
        visible: true,
        rect: rect(500, 200, 1000, 800),
        style: 0x96C7_0000,
        ex_style: 0x100,
        owner: 0,
        parent: 0,
        children: vec![],
        has_adfit_child: Some(false),
    };
    assert_eq!(evaluate_window(&chat, Some(&main)), Decision::Ignore);
}

#[test]
fn weak_signal_single_token_never_confirmed() {
    // AdFit 자식만 있고 나머지가 없으면 관찰만 (I07).
    let main = main_window();
    let mut weak = banner(1);
    weak.ex_style = 0x100; // NOACTIVATE 제거
    weak.rect = rect(100, 100, 500, 200); // 기하학 불일치
    assert_ne!(
        evaluate_window(&weak, Some(&main)),
        Decision::ConfirmedAd(1)
    );
}

#[test]
fn incomplete_observation_never_confirmed() {
    // has_adfit_child == None(불완전)이면 강한 판정 불가 (I06).
    let main = main_window();
    let mut unknown = banner(2);
    unknown.has_adfit_child = None;
    assert_ne!(
        evaluate_window(&unknown, Some(&main)),
        Decision::ConfirmedAd(2)
    );
}

#[test]
fn geometry_boundary_edges() {
    let main = main_window();
    // 높이 하한(110) 경계: bottom-top = 110 → 허용.
    let mut low = banner(10);
    low.rect = Rect {
        left: 1277,
        top: 921,
        right: 1917,
        bottom: 1031,
    };
    assert_eq!(
        evaluate_window(&low, Some(&main)),
        Decision::ConfirmedAd(10)
    );
    // 높이 109 → 하한 미달이므로 Confirmed 불가.
    let mut under = banner(11);
    under.rect = Rect {
        left: 1277,
        top: 922,
        right: 1917,
        bottom: 1031,
    };
    assert_ne!(
        evaluate_window(&under, Some(&main)),
        Decision::ConfirmedAd(11)
    );
}

#[test]
fn class_pattern_rejects_non_qt() {
    assert!(class_is_qt_window("Qt6103QWindowIcon"));
    assert!(class_is_qt_window("Qt690QWindowIcon"));
    assert!(!class_is_qt_window("Chrome_WidgetWin_1"));
    assert!(!class_is_qt_window("EVA_Window"));
    assert!(!class_is_qt_window("Qt6103QWindow"));
}

#[test]
fn uia_only_is_observe_only() {
    assert_eq!(evaluate_uia_only_element(), Decision::ObserveOnly);
}

#[test]
fn snapshot_order_independent() {
    // P1: 노드 순서가 바뀌어도 동일 판정.
    let main = main_window();
    let nodes = vec![main.clone(), banner(1), banner(2)];
    let mut shuffled = vec![banner(2), main.clone(), banner(1)];
    let a = evaluate_snapshot(&nodes, Some(&main));
    let b = evaluate_snapshot(&shuffled, Some(&main));
    assert_eq!(a, b);
    let _ = find_main_window(&shuffled).expect("main must be found");
    let _ = &mut shuffled;
}

#[test]
fn monotonic_safety_unknown_fields_reduce_permission() {
    // P5: 필드를 unknown으로 만들수록 허용이 늘어나지 않는다.
    let main = main_window();
    let full = banner(99);
    let full_decision = evaluate_window(&full, Some(&main));
    let mut partial = full.clone();
    partial.has_adfit_child = None;
    let partial_decision = evaluate_window(&partial, Some(&main));
    // full이 Confirmed면 partial은 Confirmed가 아니어야 한다.
    if full_decision == Decision::ConfirmedAd(99) {
        assert_ne!(partial_decision, Decision::ConfirmedAd(99));
    }
}

#[test]
fn profile_pattern_matcher_honors_anchors_and_wildcards() {
    // 프로파일의 `^Qt6.*QWindowIcon$` 형태를 정규식 없이 해석한다.
    assert!(pattern_matches("^Qt6.*QWindowIcon$", "Qt6103QWindowIcon"));
    assert!(!pattern_matches("^Qt6.*QWindowIcon$", "Qt6103QWindowIconX"));
    assert!(!pattern_matches("^Qt6.*QWindowIcon$", "XQt6QWindowIcon"));
    assert!(!pattern_matches("^Qt6.*QWindowIcon$", "Qt6QWindow"));
    // 앵커 없으면 부분 문자열 포함으로 족하다.
    assert!(pattern_matches("QWindowIcon", "xxQWindowIconyy"));
    assert!(!pattern_matches("QWindowIcon", "QWindow"));
    // 전부 와일드카드면 항상 참이다.
    assert!(pattern_matches(".*", "anything"));
    assert!(pattern_matches("^.*$", ""));
}

#[test]
fn exact_class_patterns_do_not_match_repeated_names_and_trailing_wildcards_work() {
    assert!(!pattern_matches(
        "^Qt6QWindowIcon$",
        "Qt6QWindowIconExtraQt6QWindowIcon"
    ));
    assert!(pattern_matches("^Qt6.*$", "Qt6103QWindowIcon"));
    assert!(pattern_matches("^.*Icon$", "Qt6IconOtherIcon"));
    assert!(!pattern_matches("^ab.*ab$", "ab"));
    assert!(pattern_matches("^ab.*ab$", "abab"));
}

#[test]
fn pattern_matcher_agrees_with_small_backtracking_oracle() {
    fn match_at(pattern: &[u8], text: &[u8], end: bool) -> bool {
        if pattern.is_empty() {
            return !end || text.is_empty();
        }
        if pattern.starts_with(b".*") {
            return (0..=text.len()).any(|count| match_at(&pattern[2..], &text[count..], end));
        }
        !text.is_empty() && pattern[0] == text[0] && match_at(&pattern[1..], &text[1..], end)
    }
    let mut patterns = vec![String::new()];
    let mut level = vec![String::new()];
    for _ in 0..3 {
        level = level
            .iter()
            .flat_map(|head| ["a", "b", ".*"].map(|tail| format!("{head}{tail}")))
            .collect();
        patterns.extend(level.clone());
    }
    let mut texts = vec![String::new()];
    let mut level = vec![String::new()];
    for _ in 0..4 {
        level = level
            .iter()
            .flat_map(|head| ["a", "b"].map(|tail| format!("{head}{tail}")))
            .collect();
        texts.extend(level.clone());
    }
    for pattern in patterns {
        for text in &texts {
            for start in [false, true] {
                for end in [false, true] {
                    let expected = (0..=text.len())
                        .filter(|offset| !start || *offset == 0)
                        .any(|offset| {
                            match_at(pattern.as_bytes(), &text.as_bytes()[offset..], end)
                        });
                    let decorated = format!(
                        "{}{}{}",
                        if start { "^" } else { "" },
                        pattern,
                        if end { "$" } else { "" }
                    );
                    assert_eq!(
                        pattern_matches(&decorated, text),
                        expected,
                        "pattern={decorated:?} text={text:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn unsupported_profile_actions_are_rejected_before_execution() {
    let profile: serde_json::Value =
        serde_json::from_str(&minimal_profile_json(1, &"ab".repeat(32))).unwrap();
    for (field, value) in [
        ("action", "None"),
        ("strategy", "observe_only"),
        ("child_ad_token", ""),
    ] {
        let mut invalid = profile.clone();
        invalid["rules"]["bottom_banner"][field] = value.into();
        assert!(
            LayoutProfile::parse_json(&invalid.to_string()).is_err(),
            "{field}"
        );
    }
}

#[test]
fn geometry_at_signed_coordinate_limits_stays_observe_only() {
    let mut main = main_window();
    let mut ad = banner(99);
    main.rect.top = i32::MAX - 1000;
    main.rect.bottom = i32::MAX;
    ad.rect.top = i32::MIN + 75;
    ad.rect.bottom = i32::MIN + 200;
    assert_ne!(evaluate_window(&ad, Some(&main)), Decision::ConfirmedAd(99));
    let profile =
        LayoutProfile::parse_json(include_str!("../../../profiles/beta-26.9.2.447.json")).unwrap();
    assert_ne!(
        qt6_core::evaluate_with_profile(
            &ad,
            Some(&main),
            Some(&main),
            &profile.rules.bottom_banner
        ),
        Decision::ConfirmedAd(99)
    );
}

#[test]
fn profile_validation_rejects_bad_schema_and_hash() {
    let valid = minimal_profile_json(1, &"ab".repeat(32));
    let profile = LayoutProfile::parse_json(&valid).expect("minimal valid parses");
    assert_eq!(profile.profile_id, "test-profile");
    assert!(!profile.allow_mutation);

    let wrong_schema = minimal_profile_json(2, &"ab".repeat(32));
    let err = LayoutProfile::parse_json(&wrong_schema).unwrap_err();
    assert!(err.to_string().contains("schema_version"));

    let short_hash = minimal_profile_json(1, "abc");
    let err = LayoutProfile::parse_json(&short_hash).unwrap_err();
    assert!(err.to_string().contains("sha256"));

    let err = LayoutProfile::parse_json("{not json}").unwrap_err();
    assert!(err.to_string().contains("json"));
}

#[test]
fn profile_matching_ignores_case_and_whitespace() {
    let profile = LayoutProfile::parse_json(&minimal_profile_json(1, &"AB".repeat(32))).unwrap();
    assert!(profile.matches_executable("kakaotalkui.exe"));
    assert!(profile.matches_executable("  KakaoTalkUI.EXE  "));
    assert!(!profile.matches_executable("KakaoTalk.exe"));
    assert!(profile.matches_hash(&"ab".repeat(32)));
    assert!(!profile.matches_hash(&"cd".repeat(32)));
}
