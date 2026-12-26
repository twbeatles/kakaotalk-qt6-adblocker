//! 안전 게이트·저널·엔진 통합 테스트 (Fake 후면).

use qt6_core::{BottomBannerRule, LayoutProfile, Rect, WindowNode};
use qt6_engine::{
    Engine, GateContext, GateVerdict, ProcessInfo, RestoreStatus, TargetVerifier, decide,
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
fn write_ahead_failure_prevents_hide_and_recovery_requires_the_owned_hidden_window() {
    let mut fake = backend_with_banner();
    let hwnd = banner().hwnd;
    let dir = std::env::temp_dir().join(format!("qt6adb-hide-intent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("journal.json");
    let mut engine = Engine::new();

    let blocked_path = dir.join("destination-directory");
    assert!(!engine.load_journal(&blocked_path).unwrap());
    std::fs::create_dir(&blocked_path).unwrap();
    assert!(Engine::new().load_journal(&blocked_path).is_err());
    let rejected = engine.apply(&mut fake, 5708, 12345, true);
    assert!(rejected.journal_error.is_some());
    assert_eq!(fake.hide_calls, 0);
    assert!(engine.journal.is_empty());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

    assert!(!engine.load_journal(&path).unwrap());
    let applied = engine.apply(&mut fake, 5708, 12345, true);
    assert_eq!(applied.mutations, 1);
    assert!(fake.is_hidden(hwnd));
    let restart = |fake: &mut FakeWin32| {
        let mut restarted = Engine::new();
        assert!(restarted.load_journal(&path).unwrap());
        restarted.prepare_generation(5708, 12345, None);
        restarted.restore(fake, 5708, 12345)
    };
    assert_eq!(restart(&mut fake)[0].status, RestoreStatus::Restored);
    assert_eq!(fake.show_calls, 1);

    // Same durable intent with the original visible state: a crash before hide.
    assert_eq!(restart(&mut fake)[0].status, RestoreStatus::Restored);
    assert_eq!(fake.show_calls, 1);

    // Same numeric handle and process but a new window instance.
    fake.add_window(banner(), vec![]);
    fake.hide_window(hwnd).unwrap();
    assert_eq!(restart(&mut fake)[0].status, RestoreStatus::NotOwned);
    assert!(fake.is_hidden(hwnd));
    assert_eq!(fake.show_calls, 1);
    std::fs::remove_dir_all(dir).unwrap();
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
    assert!(
        out.denied
            .iter()
            .any(|(h, r)| *h == 199652 && r == "AlreadyHidden")
    );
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
fn missing_main_window_is_reported_not_silent() {
    // 메인 창이 없으면 강한 판정이 나올 수 없고, 그 사실이 노출되어야 한다.
    let mut engine = Engine::new();
    let mut fake = FakeWin32::new();
    fake.add_window(banner(), vec![(1, "AdFit NAS Advertisement".to_string())]);
    let rows = engine.shadow(&fake, 5708, true);
    assert!(engine.main_missing());
    assert!(rows.iter().all(|r| r.decision != "CONFIRMED_AD"));
    // 메인 창이 있으면 플래그가 내려간다.
    let mut engine = Engine::new();
    let fake = backend_with_banner();
    let rows = engine.shadow(&fake, 5708, true);
    assert!(!engine.main_missing());
    assert!(rows.iter().any(|r| r.decision == "CONFIRMED_AD"));
}

#[test]
fn stale_generation_is_retired_once_not_reported_twice() {
    // 구세대 항목은 퇴역 시 1회 NotOwned로 보고되고, 이후 restore_all에서는
    // 다시 보고·저장되지 않아야 한다 (저널 팽창·반복 보고 방지).
    use qt6_engine::RestoreJournal;
    let mut fake = backend_with_banner();
    let mut journal = RestoreJournal::new();
    journal.record_hide(199652, 1111, 22222, "Qt6103QWindowIcon", true, 1);
    let retired = journal.retire_stale_generations(5708, 99999, Some(&Default::default()));
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].status, RestoreStatus::NotOwned);
    let records = journal.restore_all(&mut fake, 5708, 99999);
    assert!(
        records.is_empty(),
        "retired entries must not be re-reported: {records:?}"
    );
    assert!(journal.pending().is_empty());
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
fn custom_profile_token_is_used_by_observation_and_apply() {
    for (token, expected) in [
        ("Fixture Sponsored Surface", true),
        ("AdFit NAS Advertisement", false),
    ] {
        let mut fake = FakeWin32::new();
        fake.add_window(main_win(), vec![]);
        fake.add_window(banner(), vec![(1, token.into())]);
        let mut engine = Engine::new();
        let mut rule = beta_rule();
        rule.child_ad_token = "Fixture Sponsored Surface".into();
        engine.profile_rule = Some(rule);
        let rows = engine.shadow(&fake, 5708, true);
        assert_eq!(
            rows.iter().any(|row| row.decision == "CONFIRMED_AD"),
            expected
        );
        let result = engine.apply(&mut fake, 5708, 12345, true);
        assert_eq!(result.mutations, u32::from(expected));
    }
}

#[test]
fn unsupported_raw_rule_cannot_bypass_profile_validation() {
    let mut fake = backend_with_banner();
    let mut engine = Engine::new();
    let mut rule = beta_rule();
    rule.action = "None".into();
    engine.profile_rule = Some(rule);
    assert_eq!(engine.apply(&mut fake, 5708, 12345, true).mutations, 0);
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
    let kakao = Some("Kakao Corp.");
    let ok = v.verify(&info, sha, kakao, Some("26.9.2.447"));
    assert!(ok.is_ok());
    // 핀이 맞으면 유효 서명이면 충분하다 (기존 동작 유지).
    assert!(v.verify(&info, sha, Some("Other Vendor"), None).is_ok());
    // 해시 불일치 + 신뢰 서명자 → 자체 업데이트된 빌드로 신뢰.
    assert!(v.verify(&info, &"0".repeat(64), kakao, None).is_ok());
    // 해시 불일치 + 다른 서명자 → Unverified.
    assert!(
        v.verify(&info, &"0".repeat(64), Some("Kakao Corp. Evil"), None)
            .is_err()
    );
    assert!(v.verify(&info, &"0".repeat(64), Some(""), None).is_err());
    // 서명 무효 → Unverified (핀이 맞아도).
    assert!(v.verify(&info, sha, None, Some("26.9.2.447")).is_err());
    assert!(v.verify(&info, &"0".repeat(64), None, None).is_err());
    // 버전 드리프트(명시 시) → Unverified.
    assert!(v.verify(&info, sha, kakao, Some("99.0.0.0")).is_err());
}

#[test]
fn verifier_without_trusted_signer_stays_hash_pinned() {
    let mut profile =
        LayoutProfile::parse_json(include_str!("../../../profiles/beta-26.9.2.447.json")).unwrap();
    profile.binary.trusted_signer = None;
    let v = TargetVerifier::new(profile);
    let info = ProcessInfo {
        pid: 5708,
        exe_path: "C:\\Apps\\Kakao\\KakaoTalkUI.exe".to_string(),
        process_start: 999,
    };
    assert!(
        v.verify(&info, &"0".repeat(64), Some("Kakao Corp."), None)
            .is_err()
    );
}

#[test]
fn profile_parses_and_rejects_bad_schema() {
    assert!(LayoutProfile::parse_json(PROFILE_JSON).is_ok());
    let bad = PROFILE_JSON.replace("\"schema_version\": 1", "\"schema_version\": 2");
    assert!(LayoutProfile::parse_json(&bad).is_err());
}

#[test]
fn retire_stale_generations_bounds_journal_across_restarts() {
    use qt6_engine::RestoreJournal;
    let mut j = RestoreJournal::new();
    j.record_hide(199652, 5708, 111, "Qt6103QWindowIcon", true, 1); // 구세대
    j.record_hide(134160, 5708, 222, "Qt6103QWindowIcon", true, 2); // 현세대
    // 현 세대가 아닌 항목만 NotOwned로 종료된다 (restore_all 판정과 동일).
    let retired = j.retire_stale_generations(5708, 222, None);
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].hwnd, 199652);
    assert_eq!(retired[0].status, RestoreStatus::NotOwned);
    assert_eq!(j.pending().len(), 1);
    assert_eq!(j.pending()[0].hwnd, 134160);
    // 멱등: 재실행해도 추가 정리 없음.
    assert!(j.retire_stale_generations(5708, 222, None).is_empty());
    // 현 세대 항목은 종료 시 정상 복원된다.
    let mut fake = backend_with_banner();
    let stamp = fake.stamp_window(134160).unwrap();
    j.bind_identity(134160, 5708, 222, stamp, 0);
    let records = j.restore_all(&mut fake, 5708, 222);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].status, RestoreStatus::Restored);
}

#[test]
fn reused_hwnd_in_same_process_is_never_restored_even_with_same_class() {
    for same_class in [false, true] {
        let mut engine = Engine::new();
        let mut fake = backend_with_banner();
        assert_eq!(engine.apply(&mut fake, 5708, 12345, true).mutations, 1);
        let mut replacement = banner();
        replacement.owner = 0;
        if !same_class {
            replacement.class_name = "NormalSettingsDialog".into();
        }
        fake.add_window(replacement, vec![]);
        let records = engine.restore(&mut fake, 5708, 12345);
        assert_eq!(records[0].status, RestoreStatus::NotOwned);
        assert_eq!(fake.show_calls, 0);
    }
}

#[test]
fn legacy_journal_without_instance_stamp_fails_closed() {
    let mut fake = backend_with_banner();
    let mut journal = qt6_engine::RestoreJournal::new();
    journal.record_hide(199652, 5708, 12345, "Qt6103QWindowIcon", true, 1);
    assert_eq!(
        journal.restore_all(&mut fake, 5708, 12345)[0].status,
        RestoreStatus::NotOwned
    );
    assert_eq!(fake.show_calls, 0);
}

#[test]
fn unknown_process_generation_does_not_retire_recovery_records() {
    let mut journal = qt6_engine::RestoreJournal::new();
    journal.record_hide(77, 42, 123, "Qt6QWindowIcon", true, 1);
    assert!(journal.retire_stale_generations(0, 0, None).is_empty());
    assert!(journal.retire_stale_generations(42, 0, None).is_empty());
    assert_eq!(journal.pending().len(), 1);
    // 생존 여부를 모르면(열거 실패) 다른 PID의 기록을 닫지 않는다.
    assert!(journal.retire_stale_generations(43, 124, None).is_empty());
    let dead = std::collections::HashSet::from([43]);
    assert_eq!(
        journal.retire_stale_generations(43, 124, Some(&dead)).len(),
        1
    );
}

#[cfg(windows)]
#[test]
fn temporarily_unreadable_journal_preserves_the_owned_window_for_retry() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("qt6adb-journal-locked-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("journal.json");
    let mut fake = backend_with_banner();
    let mut original = Engine::new();
    original.load_journal(&path).unwrap();
    original.prepare_generation(5708, 12345, None);
    assert_eq!(original.apply(&mut fake, 5708, 12345, true).mutations, 1);
    let before = std::fs::read(&path).unwrap();

    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let mut recovered = Engine::new();
    assert!(recovered.load_journal(&path).is_err());
    assert!(fake.is_hidden(banner().hwnd));
    drop(lock);

    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(recovered.load_journal(&path).unwrap());
    recovered.prepare_generation(5708, 12345, None);
    assert_eq!(
        recovered.restore(&mut fake, 5708, 12345)[0].status,
        RestoreStatus::Restored
    );
    assert_eq!(fake.show_calls, 1);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn non_utf8_journal_is_not_replaced_with_an_empty_success() {
    use qt6_engine::RestoreJournal;
    let dir = std::env::temp_dir().join(format!("qt6adb-journal-encoding-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("journal.json");
    let bytes = [0xff, 0xfe, 0x00];
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(
        RestoreJournal::load(&path).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert!(!path.exists());
    let backup = std::fs::read_dir(&dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read(&backup).unwrap(), bytes);
    std::fs::remove_file(backup).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn corrupt_journal_backups_are_capped() {
    use qt6_engine::RestoreJournal;
    let dir = std::env::temp_dir().join(format!("qt6adb-jbak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for ts in [
        1000000000u64,
        1000000001,
        1000000002,
        1000000003,
        1000000004,
    ] {
        std::fs::write(dir.join(format!("j.corrupt-{ts}.bak")), b"{}").unwrap();
    }
    let path = dir.join("j.json");
    std::fs::write(&path, b"{not json").unwrap();
    assert_eq!(
        RestoreJournal::load(&path).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    let baks: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.ends_with(".bak")))
        .collect();
    assert_eq!(baks.len(), 3);
    // 방금 만든 백업(현재 epoch, 가장 큼)이 보존된다.
    assert!(baks.iter().any(|e| {
        e.file_name()
            .to_str()
            .is_some_and(|n| !n.contains("100000000"))
    }));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn candidates_track_only_live_snapshot() {
    let mut engine = Engine::new();
    let fake = backend_with_banner();
    let _ = engine.shadow(&fake, 5708, true);
    assert_eq!(engine.candidates.len(), 2);
    // 빈 스냅샷 뒤에는 죽은 hwnd가 남지 않는다.
    let empty = FakeWin32::new();
    let _ = engine.shadow(&empty, 5708, true);
    assert!(engine.candidates.is_empty());
}

#[test]
fn prune_dead_entries_keeps_live_and_current() {
    use qt6_engine::RestoreJournal;
    let mut j = RestoreJournal::new();
    j.record_hide(11, 100, 111, "Qt6103QWindowIcon", true, 1); // 사망
    j.record_hide(22, 200, 222, "Qt6103QWindowIcon", true, 2); // 살아있는 타 프로세스
    j.record_hide(33, 300, 333, "Qt6103QWindowIcon", true, 3); // 현재 타깃
    let live: std::collections::HashSet<i64> = [200].into_iter().collect();
    let pruned = j.prune_dead_entries(300, &live);
    assert_eq!(pruned.len(), 1);
    assert_eq!(pruned[0].hwnd, 11);
    assert_eq!(pruned[0].status, RestoreStatus::AlreadyGone);
    assert_eq!(j.pending().len(), 2);
    // 멱등: 재실행해도 추가 정리 없음.
    assert!(j.prune_dead_entries(300, &live).is_empty());
    // 타깃 미실행(0, 0)이면 전부 정리된다 (소유자와 함께 창도 사망).
    let all = j.prune_dead_entries(0, &std::collections::HashSet::new());
    assert_eq!(all.len(), 2);
    assert!(j.pending().is_empty());
}

#[test]
fn concurrent_saves_never_corrupt_journal() {
    use qt6_engine::RestoreJournal;
    let dir = std::env::temp_dir().join(format!("qt6adb-journal-race-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("j.json");
    std::thread::scope(|s| {
        for t in 0..8 {
            let path = path.clone();
            s.spawn(move || {
                for i in 0..25 {
                    let mut j = RestoreJournal::new();
                    j.record_hide(1000 + t * 100 + i, 1, 2, "C", true, i as u64);
                    let _ = j.save(&path);
                }
            });
        }
    });
    // 최종 파일은 항상 유효한 저널이어야 한다 (찢김 없음).
    let (loaded, ok) = RestoreJournal::load(&path).unwrap();
    assert!(ok, "concurrent saves must leave a parseable journal");
    assert_eq!(loaded.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn apply_after_restart_restores_current_generation_despite_pid_reuse() {
    // ISSUE-001 회귀: PID·HWND가 재사용된 새 세대의 은닉이 구세대 항목에
    // 묶이면 복원이 영구히 건너뛰어진다. 세대 정리 후 적용하면 현 세대가 복원된다.
    let mut engine = Engine::new();
    let mut fake = backend_with_banner();
    // 세대 A에서 적용.
    assert_eq!(engine.apply(&mut fake, 5708, 111, true).mutations, 1);
    // 카카오톡 재시작: 같은 PID·HWND 값이 재사용되고 창은 다시 보인다.
    fake.show_window_noactivate(199652)
        .expect("reshow after restart");
    // 구세대 정리: 이전 항목은 현 세대가 복원할 수 없으므로 NotOwned 종료.
    let retired = engine.prepare_generation(5708, 222, None);
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].status, RestoreStatus::NotOwned);
    // 새 세대에서 적용하면 별도 항목으로 기록된다.
    assert_eq!(engine.apply(&mut fake, 5708, 222, true).mutations, 1);
    assert_eq!(engine.journal.pending().len(), 1);
    let records = engine.restore(&mut fake, 5708, 222);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].status, RestoreStatus::Restored);
    assert!(engine.journal.pending().is_empty());
}

/// 입력 조건: A(5708)의 창을 숨긴 뒤 다른 카카오톡 B(42)가 현재 대상이 된다.
/// 기대 결과: A가 살아 있으면 기록이 남아 나중에 복원되고, 죽었으면
/// `AlreadyGone`으로 닫힌다 (ISSUE-039).
#[test]
fn another_live_process_keeps_its_restore_record() {
    use std::collections::HashSet;
    let mut engine = Engine::new();
    let mut fake = backend_with_banner();
    assert_eq!(engine.apply(&mut fake, 5708, 12345, true).mutations, 1);
    let live = HashSet::from([42, 5708]);
    assert!(engine.prepare_generation(42, 999, Some(&live)).is_empty());
    assert_eq!(
        engine.restore(&mut fake, 42, 999)[0].status,
        RestoreStatus::NotOwned
    );
    assert_eq!(engine.journal.unresolved_for(42, 999), 1);
    assert!(!fake.window_detail(199652).unwrap().visible);

    assert!(
        engine
            .prepare_generation(5708, 12345, Some(&live))
            .is_empty()
    );
    assert_eq!(engine.journal.unresolved_for(5708, 12345), 0);
    let records = engine.restore(&mut fake, 5708, 12345);
    assert_eq!(records[0].status, RestoreStatus::Restored);
    assert!(fake.window_detail(199652).unwrap().visible);

    let mut engine = Engine::new();
    assert_eq!(engine.apply(&mut fake, 5708, 12345, true).mutations, 1);
    let retired = engine.prepare_generation(42, 999, Some(&HashSet::from([42])));
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].status, RestoreStatus::AlreadyGone);
    assert_eq!(engine.journal.unresolved_for(42, 999), 0);
}

#[test]
fn restored_entries_are_not_persisted() {
    use qt6_engine::RestoreJournal;
    let dir = std::env::temp_dir().join(format!("qt6adb-journal-compact-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("j.json");
    let mut j = RestoreJournal::new();
    for hwnd in 0..1000 {
        j.record_hide(500_000 + hwnd, 5708, 12345, "Qt6103QWindowIcon", true, 1);
    }
    // 다른 세대의 미복원 항목은 남아야 한다.
    j.record_hide(77, 4242, 999, "Qt6103QWindowIcon", true, 2);
    let mut fake = backend_with_banner();
    let records = j.restore_all(&mut fake, 5708, 12345);
    assert_eq!(records.len(), 1001);
    j.save(&path).unwrap();
    let (loaded, ok) = RestoreJournal::load(&path).unwrap();
    assert!(ok);
    assert_eq!(loaded.len(), 1, "only the unrestored entry survives");
    assert_eq!(loaded.pending()[0].hwnd, 77);
    let _ = std::fs::remove_dir_all(&dir);
}
