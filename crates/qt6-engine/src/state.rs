//! 상태 기계: 관찰 → 판정 → 안전 게이트 → 적용 → 복원.
//!
//! ```text
//! START → TARGET_DISCOVERY → VERIFIED? ─no─> NO_TOUCH
//!   → OBSERVE → CLASSIFY → SAFETY_GATE ─deny─> OBSERVE_ONLY
//!   → CAPTURE_ORIGINAL_STATE → REVERIFY → HIDE → VERIFY_RESULT
//! → OFF/EXIT → RESTORE_OWNED_CHANGES → RELEASE
//! ```

use std::time::{SystemTime, UNIX_EPOCH};

use qt6_core::{Decision, WindowNode, evaluate_window, find_main_window};
use qt6_win32::{Win32Backend, collect_snapshot_with_token};
use serde::{Deserialize, Serialize};

use super::gate::{GateContext, GateVerdict, decide};
use super::journal::{JournalEntry, RestoreJournal, RestoreRecord};

/// 디바운스 간격 (문서 §ARCH 200ms).
pub const DEBOUNCE_MS: u64 = 200;
pub use super::journal::{RESPAWN_TRIP_COUNT, RESPAWN_WINDOW_MS};

/// 섀도우 리포트 한 행.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShadowRow {
    pub hwnd: i64,
    pub decision: String,
    pub action: String,
    pub gate: String,
    pub mutations: u32,
    /// 프로파일 자동 변경 허용 여부 (감사 추적용).
    pub profile_allows: bool,
}

/// 적용 결과.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyOutcome {
    pub hidden: Vec<i64>,
    pub denied: Vec<(i64, String)>,
    pub mutations: u32,
    /// 프로파일 불허 + 명시 승인으로 진행됐는지.
    pub profile_override: bool,
    /// A write-ahead failure aborted this round before the next hide.
    #[serde(default)]
    pub journal_error: Option<String>,
}

/// 감사 로그 행: 누가(엔진) 언제 무엇을 왜 했는지.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionRecord {
    pub at_ms: u64,
    pub hwnd: i64,
    pub action: String,
    pub reason: String,
}

/// 액션 로그 상한 (I11).
pub const MAX_ACTION_LOG: usize = 256;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 엔진: 스냅샷 평가 + 게이트 + 저널. 후면은 호출자가 주입한다.
pub struct Engine {
    pub journal: RestoreJournal,
    journal_path: Option<std::path::PathBuf>,
    pub respawn_circuit_open: bool,
    /// 경쟁 뮤테이터(구버전 차단기 등) 실행 중이면 true → 새 mutation 중단 (I15).
    pub conflicting_mutator: bool,
    /// 프로파일 규칙. 있으면 하드코딩 임계값 대신 규칙으로 판정한다.
    pub profile_rule: Option<qt6_core::BottomBannerRule>,
    /// 프로파일 자동 변경 허용 여부 (`allow_mutation`).
    /// false여도 명시적 `--apply` + 검증 빌드는 P3 승인 경로로 진행된다.
    pub profile_allows_mutation: bool,
    /// 지면별 최근 판정 (hwnd → decision 문자열).
    pub candidates: std::collections::HashMap<i64, String>,
    /// 감사 액션 로그 (상한 적용).
    pub actions: Vec<ActionRecord>,
    /// 마지막 스냅샷에서 메인 창을 찾지 못했는지.
    /// true면 기하학·소유자 신호가 없어 강한 판정이 나올 수 없다.
    pub last_snapshot_main_missing: bool,
}

impl Engine {
    pub fn new() -> Self {
        Self {
            journal: RestoreJournal::new(),
            journal_path: None,
            respawn_circuit_open: false,
            conflicting_mutator: false,
            profile_rule: None,
            profile_allows_mutation: true,
            candidates: std::collections::HashMap::new(),
            actions: Vec::new(),
            last_snapshot_main_missing: false,
        }
    }

    /// 마지막 스냅샷에서 메인 창을 찾지 못했는지.
    pub fn main_missing(&self) -> bool {
        self.last_snapshot_main_missing
    }

    fn log_action(&mut self, hwnd: i64, action: &str, reason: &str) {
        self.actions.push(ActionRecord {
            at_ms: now_ms(),
            hwnd,
            action: action.to_string(),
            reason: reason.to_string(),
        });
        if self.actions.len() > MAX_ACTION_LOG {
            let excess = self.actions.len() - MAX_ACTION_LOG;
            self.actions.drain(..excess);
        }
    }

    fn eval_node(
        &self,
        node: &WindowNode,
        main: Option<&WindowNode>,
        nodes: &[WindowNode],
    ) -> Decision {
        if let Some(rule) = &self.profile_rule {
            let owner_node = nodes
                .iter()
                .find(|n| n.hwnd == node.owner && node.owner != 0);
            qt6_core::evaluate_with_profile(node, main, owner_node, rule)
        } else {
            evaluate_window(node, main)
        }
    }

    fn profile_allows(&self) -> bool {
        self.profile_allows_mutation
    }

    /// 재등장 기록 (광고가 스스로 다시 나타남). 임계 초과 시 차단기 개방.
    /// 타격 이력은 저널에 영속되므로 프로세스 재시작 후에도 유지된다.
    pub fn note_respawn(&mut self, at_ms: u64) {
        if self
            .journal
            .note_respawn(at_ms, RESPAWN_TRIP_COUNT, RESPAWN_WINDOW_MS)
        {
            self.respawn_circuit_open = true;
        }
    }

    /// 영속 저널에서 복원한 차단기 상태 반영.
    pub fn refresh_respawn_circuit(&mut self) {
        if self.journal.respawn_hit_count() as u32 >= RESPAWN_TRIP_COUNT {
            self.respawn_circuit_open = true;
        }
    }

    /// 명시적 재적용·타깃 재시작: 차단기 래치를 푼다. 저널 타격 이력은
    /// 유지되므로, 재등장이 반복되면 `note_respawn`이 다시 차단한다
    /// (fail-closed 유지).
    pub fn reset_respawn_circuit(&mut self) {
        self.respawn_circuit_open = false;
    }

    /// Read the persisted journal before enabling write-ahead for this engine.
    pub fn load_journal(&mut self, path: &std::path::Path) -> std::io::Result<bool> {
        let (journal, loaded) = RestoreJournal::load(path)?;
        self.journal = journal;
        self.journal_path = Some(path.to_path_buf());
        self.refresh_respawn_circuit();
        Ok(loaded)
    }

    /// 영속 저널 저장.
    pub fn save_journal(&self, path: &std::path::Path) -> std::io::Result<()> {
        self.journal.save(path)
    }

    /// 이전 실행이 숨긴 창이 같은 프로세스에서 다시 보이면 재등장으로 기록.
    /// 반환값: 이번에 새로 기록된 재등장 수.
    pub fn detect_respawns<B: Win32Backend>(
        &mut self,
        backend: &B,
        target_pid: u32,
        target_process_start: u64,
        at_ms: u64,
    ) -> u32 {
        let mut fresh = 0;
        let pending: Vec<(i64, u32, u64)> = self
            .journal
            .pending()
            .iter()
            .map(|e| (e.hwnd, e.pid, e.process_start))
            .collect();
        for (hwnd, pid, start) in pending {
            if pid != target_pid || start != target_process_start {
                continue;
            }
            let visible = backend
                .window_detail(hwnd)
                .map(|n| n.visible)
                .unwrap_or(false);
            if visible {
                self.note_respawn(at_ms);
                fresh += 1;
            }
        }
        fresh
    }

    fn gate_context(
        &self,
        apply_flag: bool,
        build_verified: bool,
        pid_verified: bool,
        incomplete: bool,
    ) -> GateContext {
        GateContext {
            apply_flag,
            is_shadow: !apply_flag,
            build_verified,
            pid_verified,
            uia_only: false,
            incomplete,
            conflicting_mutator: self.conflicting_mutator,
            respawn_circuit_open: self.respawn_circuit_open,
            profile_allows_mutation: self.profile_allows(),
        }
    }

    /// 섀도우 평가: mutation 0건을 보장한다 (I01). 후면을 변경하지 않는다.
    /// (`candidates`/감사 상태만 갱신하므로 `&mut`이다.)
    pub fn shadow<B: Win32Backend>(
        &mut self,
        backend: &B,
        target_pid: u32,
        build_verified: bool,
    ) -> Vec<ShadowRow> {
        let mut stats = qt6_win32::SnapshotStats::default();
        let token = self
            .profile_rule
            .as_ref()
            .map(|rule| rule.child_ad_token.as_str())
            .unwrap_or(qt6_win32::ADFIT_TOKEN);
        let nodes = collect_snapshot_with_token(backend, target_pid, &mut stats, token);
        let main = find_main_window(&nodes);
        self.last_snapshot_main_missing = main.is_none();
        // I06: 스냅샷 전체 불완전이면 게이트에 전달한다.
        let snapshot_incomplete = stats.incomplete > 0;
        let mut rows = Vec::with_capacity(nodes.len());
        for n in &nodes {
            let d = self.eval_node(n, main, &nodes);
            let incomplete = snapshot_incomplete || n.has_adfit_child.is_none();
            let gate = decide(
                d,
                &self.gate_context(false, build_verified, true, incomplete),
            );
            let (action, gate_str) = match gate {
                GateVerdict::Allow(h) => (
                    "HIDE(allowed-but-shadow)".to_string(),
                    format!("Allow({h})"),
                ),
                GateVerdict::Deny(r) => ("NONE".to_string(), r.to_string()),
            };
            self.candidates
                .insert(n.hwnd, d.as_oracle_str().to_string());
            rows.push(ShadowRow {
                hwnd: n.hwnd,
                decision: d.as_oracle_str().to_string(),
                action,
                gate: gate_str,
                mutations: 0,
                profile_allows: self.profile_allows(),
            });
        }
        // 죽은 hwnd가 수일 상주에 쌓이지 않게 현 스냅샷만 유지한다.
        let live: std::collections::HashSet<i64> = nodes.iter().map(|n| n.hwnd).collect();
        self.candidates.retain(|hwnd, _| live.contains(hwnd));
        rows
    }

    /// 게이트 통과분만 복원 저널에 먼저 기록한 뒤 `SW_HIDE` 한다.
    pub fn apply<B: Win32Backend>(
        &mut self,
        backend: &mut B,
        target_pid: u32,
        target_process_start: u64,
        build_verified: bool,
    ) -> ApplyOutcome {
        let build_verified =
            build_verified && (self.journal_path.is_none() || target_process_start != 0);
        let mut stats = qt6_win32::SnapshotStats::default();
        let token = self
            .profile_rule
            .as_ref()
            .map(|rule| rule.child_ad_token.as_str())
            .unwrap_or(qt6_win32::ADFIT_TOKEN);
        let nodes = collect_snapshot_with_token(backend, target_pid, &mut stats, token);
        let main = find_main_window(&nodes);
        self.last_snapshot_main_missing = main.is_none();
        let mut outcome = ApplyOutcome {
            hidden: Vec::new(),
            denied: Vec::new(),
            mutations: 0,
            profile_override: !self.profile_allows(),
            journal_error: None,
        };
        for node in &nodes {
            let incomplete = node.has_adfit_child.is_none();
            let d = self.eval_node(node, main, &nodes);
            // I09 재확인: 스냅샷 PID와 타깃 PID 일치.
            let pid_ok = node.pid == target_pid;
            match decide(
                d,
                &self.gate_context(true, build_verified, pid_ok, incomplete),
            ) {
                GateVerdict::Allow(hwnd) => {
                    // TOCTOU 완화: 적용 직전 생존·소유 재확인.
                    if !backend.is_window(hwnd) || backend.window_pid(hwnd) != Some(target_pid) {
                        outcome.denied.push((hwnd, "HandleReuseFence".to_string()));
                        self.log_action(hwnd, "DENY", "HandleReuseFence");
                        continue;
                    }
                    if !node.visible {
                        // 이미 숨겨져 있다: 숨길 이유가 없고 복원 시 SHOWNA로
                        // 보이게 만들면 앱 상태가 바뀌므로 건너뛴다.
                        outcome.denied.push((hwnd, "AlreadyHidden".to_string()));
                        self.log_action(hwnd, "SKIP", "AlreadyHidden");
                        continue;
                    }
                    let Some(stamp) = backend.stamp_window(hwnd) else {
                        outcome
                            .denied
                            .push((hwnd, "WindowIdentityUnavailable".into()));
                        continue;
                    };
                    let previous_journal = self.journal.clone();
                    self.journal.record_hide(
                        hwnd,
                        target_pid,
                        target_process_start,
                        &node.class_name,
                        true,
                        now_ms(),
                    );
                    self.journal.bind_identity(
                        hwnd,
                        target_pid,
                        target_process_start,
                        stamp,
                        node.owner,
                    );
                    if let Some(path) = &self.journal_path
                        && let Err(error) = self.journal.save(path)
                    {
                        self.journal = previous_journal;
                        outcome.journal_error = Some(error.to_string());
                        self.log_action(hwnd, "DENY", "JournalWriteFailed");
                        outcome.denied.push((hwnd, "JournalWriteFailed".into()));
                        break;
                    }
                    // Durable I/O widened the gap since the snapshot. Recheck the
                    // same live, still-visible instance before calling SW_HIDE.
                    if backend.window_stamp(hwnd) != Some(stamp)
                        || !backend.window_detail(hwnd).is_some_and(|live| {
                            live.pid == target_pid
                                && live.visible
                                && live.class_name == node.class_name
                                && live.owner == node.owner
                        })
                    {
                        outcome.denied.push((hwnd, "HandleReuseFence".into()));
                        self.log_action(hwnd, "DENY", "HandleReuseFence");
                        continue;
                    }
                    if backend.hide_window(hwnd).is_ok() {
                        outcome.hidden.push(hwnd);
                        outcome.mutations += 1;
                        self.candidates
                            .insert(node.hwnd, d.as_oracle_str().to_string());
                        self.log_action(hwnd, "HIDE", "gate-allow");
                    } else {
                        outcome.denied.push((hwnd, "ActionFailed".to_string()));
                        self.log_action(hwnd, "DENY", "ActionFailed");
                    }
                }
                GateVerdict::Deny(reason) => {
                    if !matches!(d, Decision::Ignore) {
                        outcome.denied.push((node.hwnd, reason.to_string()));
                        self.log_action(node.hwnd, "DENY", reason);
                    }
                    self.candidates
                        .insert(node.hwnd, d.as_oracle_str().to_string());
                }
            }
        }
        // 죽은 hwnd가 수일 상주에 쌓이지 않게 현 스냅샷만 유지한다.
        let live: std::collections::HashSet<i64> = nodes.iter().map(|n| n.hwnd).collect();
        self.candidates.retain(|hwnd, _| live.contains(hwnd));
        outcome
    }

    /// 적용·복원 전 세대 정리: 죽은 소유자 항목을 닫고, 현 세대가 복원할 수
    /// 없는 구세대 미복원 항목을 `NotOwned`으로 종료한다.
    ///
    /// 저널을 읽는 모든 진입점(`apply` 단발·`restore`·상주 재탐색·종료)이 이
    /// 함수를 거쳐야 한다. 호출자마다 정리를 흩어두면 단발 경로처럼 누락이
    /// 생겨, PID·HWND 재사용 시 현 세대의 은닉이 구세대 항목에 묶인다.
    pub fn prepare_generation(
        &mut self,
        current_pid: u32,
        current_process_start: u64,
        live: Option<&std::collections::HashSet<i64>>,
    ) -> Vec<RestoreRecord> {
        let mut records = live
            .map(|pids| self.journal.prune_dead_entries(current_pid, pids))
            .unwrap_or_default();
        // Missing/unknown target identity is not evidence of a new generation.
        if current_pid != 0 && current_process_start != 0 {
            records.extend(self.journal.retire_stale_generations(
                current_pid,
                current_process_start,
                live,
            ));
        }
        records
    }

    /// 종료·OFF 시 복원: 저널 소유분만.
    pub fn restore<B: Win32Backend>(
        &mut self,
        backend: &mut B,
        current_pid: u32,
        current_process_start: u64,
    ) -> Vec<RestoreRecord> {
        self.journal
            .restore_all(backend, current_pid, current_process_start)
    }

    pub fn journal_entries(&self) -> Vec<&JournalEntry> {
        self.journal.pending()
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}
