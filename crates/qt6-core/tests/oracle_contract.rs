//! 독립 오라클 계약 테스트: `tests/oracle/contract_cases.json` 정답과 엔진 판정 비교.
//!
//! 정답은 사람이 사전에 라벨링한 값이며, 본 테스트는 구현 함수를 정답 생성에 쓰지 않는다.

use qt6_core::{evaluate_window, is_safe_to_hide, proposed_action, Rect, WindowNode};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct OracleFile {
    cases: Vec<OracleCase>,
}

#[derive(Debug, Deserialize)]
struct OracleCase {
    case_id: String,
    target: OracleWindow,
    main_window: Option<OracleWindow>,
    expected: OracleExpected,
}

#[derive(Debug, Deserialize)]
struct OracleWindow {
    hwnd: i64,
    pid: u32,
    class_name: String,
    title: String,
    visible: bool,
    #[serde(default)]
    style: u32,
    #[serde(default)]
    ex_style: u32,
    owner: i64,
    rect: OracleRect,
    #[serde(default)]
    has_adfit_child: bool,
}

#[derive(Debug, Deserialize)]
struct OracleRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[derive(Debug, Deserialize)]
struct OracleExpected {
    decision: String,
    proposed_action: String,
    is_safe_to_hide: bool,
}

fn to_node(w: &OracleWindow) -> WindowNode {
    WindowNode {
        hwnd: w.hwnd,
        pid: w.pid,
        class_name: w.class_name.clone(),
        title: w.title.clone(),
        visible: w.visible,
        rect: Rect {
            left: w.rect.left,
            top: w.rect.top,
            right: w.rect.right,
            bottom: w.rect.bottom,
        },
        style: w.style,
        ex_style: w.ex_style,
        owner: w.owner,
        parent: 0,
        children: Vec::new(),
        has_adfit_child: Some(w.has_adfit_child),
    }
}

fn load_oracle() -> OracleFile {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = std::path::Path::new(manifest_dir).join("../../tests/oracle/contract_cases.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("oracle file missing at {}: {e}", path.display()));
    serde_json::from_str(&text).expect("oracle json must parse")
}

#[test]
fn oracle_contract_all_cases() {
    let oracle = load_oracle();
    assert!(!oracle.cases.is_empty(), "oracle must define cases");
    for case in &oracle.cases {
        let target = to_node(&case.target);
        let main = case.main_window.as_ref().map(to_node);
        let decision = evaluate_window(&target, main.as_ref());
        let action = proposed_action(decision);
        let safe = is_safe_to_hide(decision);
        assert_eq!(
            decision.as_oracle_str(),
            case.expected.decision,
            "case {}: decision mismatch",
            case.case_id
        );
        assert_eq!(
            action.as_oracle_str(),
            case.expected.proposed_action,
            "case {}: action mismatch",
            case.case_id
        );
        assert_eq!(
            safe, case.expected.is_safe_to_hide,
            "case {}: is_safe_to_hide mismatch",
            case.case_id
        );
    }
}

#[test]
fn oracle_case_ids_unique() {
    let oracle = load_oracle();
    let mut ids: Vec<&str> = oracle.cases.iter().map(|c| c.case_id.as_str()).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), before, "case_id must be unique");
}
