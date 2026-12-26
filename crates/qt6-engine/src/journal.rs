//! `RestoreJournal`: 당사 프로세스가 실제로 숨긴 창만 복원한다 (I08).
//!
//! - 첫 원본 스냅샷을 유지한다: 같은 창에 대한 2회 hide는 덮어쓰지 않는다 (R06).
//! - 복원 전 PID·생성시각·클래스를 재확인한다 (I09).
//! - 결과는 `Restored/AlreadyGone/NotOwned/Failed`로 구분 보고한다 (R01~R07).

use qt6_win32::{Win32Backend, Win32Error};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

static SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

/// 고유 임시명: 고정 `tmp`에 두 프로세스/스레드가 동시 기록하면 찢긴
/// 내용이 rename되어 저널 전체가 손상본으로 격리된다. pid+일련번호로
/// 겹치지 않게 한다 (크래시 잔재 1개는 다음 저장에 영향 없음).
fn unique_tmp(path: &std::path::Path) -> std::path::PathBuf {
    let seq = SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
    path.with_extension(format!("tmp-{}-{seq}", std::process::id()))
}

/// 저널 항목.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    pub hwnd: i64,
    pub pid: u32,
    pub process_start: u64,
    pub class_name: String,
    #[serde(default)]
    pub window_stamp: Option<u64>,
    #[serde(default)]
    pub owner: Option<i64>,
    /// 은닉 직전 가시 상태. 이미 숨겨져 있었으면 복원 시 SHOWNA 금지
    /// (앱 상태를 바꾸지 않는다).
    pub was_visible: bool,
    pub hidden_at_ms: u64,
    pub restored: bool,
}

/// 저널 파일 형식 버전.
pub const JOURNAL_SCHEMA_VERSION: u32 = 1;
/// 손상 백업 보관 상한. 진단용으로 최신만 남긴다.
pub const MAX_CORRUPT_BACKUPS: usize = 3;

/// 오래된 손상 백업을 지운다. 파일명에 epoch 초가 들어가므로 사전순이 시간순이다.
fn prune_corrupt_backups(path: &std::path::Path) {
    let Some(parent) = path.parent() else {
        return;
    };
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return;
    };
    let prefix = format!("{stem}.corrupt-");
    let mut baks: Vec<std::fs::DirEntry> = std::fs::read_dir(parent)
        .map(|r| r.filter_map(|e| e.ok()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|e: &std::fs::DirEntry| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".bak"))
        })
        .collect();
    baks.sort_by_key(|e| e.file_name());
    while baks.len() > MAX_CORRUPT_BACKUPS {
        let _ = std::fs::remove_file(baks[0].path());
        baks.remove(0);
    }
}
/// respawn 추적 상한 (I11).
pub const MAX_RESPAWN_HITS: usize = 64;
/// respawn 차단 윈도우 (I16): 60초 내 5회 재등장 시 해당 지면 중단.
pub const RESPAWN_WINDOW_MS: u64 = 60_000;
pub const RESPAWN_TRIP_COUNT: u32 = 5;

/// 디스크 영속 형식.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalFile {
    schema_version: u32,
    entries: Vec<JournalEntry>,
    respawn_hits_ms: Vec<u64>,
}

/// 복원 결과 코드.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestoreStatus {
    Restored,
    AlreadyGone,
    NotOwned,
    Failed,
}

/// 항목별 복원 보고.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreRecord {
    pub hwnd: i64,
    pub status: RestoreStatus,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct RestoreJournal {
    entries: Vec<JournalEntry>,
    respawn_hits_ms: Vec<u64>,
}

impl RestoreJournal {
    pub fn new() -> Self {
        Self::default()
    }

    /// A missing journal is empty. An unreadable or damaged journal requires
    /// a recovery decision before any caller replaces it.
    pub fn load(path: &std::path::Path) -> std::io::Result<(Self, bool)> {
        use std::io::ErrorKind;
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok((Self::default(), false));
            }
            Err(error) => return Err(error),
        };
        match serde_json::from_slice::<JournalFile>(&bytes) {
            Ok(f) if f.schema_version == JOURNAL_SCHEMA_VERSION => {
                // 오래된 타격은 차단기를 열면 안 되므로 현재 윈도우로 정리.
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(u64::MAX);
                // 복원 완료 항목은 다시 쓰이지 않는다: 이전 버전이 남긴 것도 버린다.
                let mut j = Self {
                    entries: f.entries.into_iter().filter(|e| !e.restored).collect(),
                    respawn_hits_ms: f.respawn_hits_ms,
                };
                j.prune_respawn(now.saturating_sub(RESPAWN_WINDOW_MS));
                j.respawn_hits_ms.sort_unstable();
                j.respawn_hits_ms.truncate(MAX_RESPAWN_HITS);
                Ok((j, true))
            }
            Ok(_) => Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "unsupported restore journal schema",
            )),
            Err(_) => {
                let bak = path.with_extension(format!(
                    "corrupt-{}.bak",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0)
                ));
                std::fs::rename(path, bak)?;
                prune_corrupt_backups(path);
                Err(std::io::Error::new(
                    ErrorKind::InvalidData,
                    "restore journal is damaged or unsupported and was quarantined",
                ))
            }
        }
    }

    /// 재등장 기록. 60초 윈도우 초과분은 버리고 64개로 상한(I11/I16).
    /// 윈도우 내 개수가 `trips` 이상이면 true(차단기 개방).
    pub fn note_respawn(&mut self, at_ms: u64, trips: u32, window_ms: u64) -> bool {
        self.respawn_hits_ms.push(at_ms);
        self.prune_respawn(at_ms.saturating_sub(window_ms).saturating_add(1));
        // 순서 섞임(out-of-order at_ms) 방어: 정렬 후 상한 적용.
        self.respawn_hits_ms.sort_unstable();
        self.respawn_hits_ms
            .truncate(MAX_RESPAWN_HITS.max(trips as usize));
        self.respawn_hits_ms.len() as u32 >= trips
    }

    fn prune_respawn(&mut self, cutoff: u64) {
        self.respawn_hits_ms.retain(|t| *t >= cutoff);
    }

    pub fn respawn_hit_count(&self) -> usize {
        self.respawn_hits_ms.len()
    }

    /// 원자적 저장: 임시파일 + rename.
    ///
    /// 미복원 항목만 기록한다. 복원 완료 항목은 다시 읽히지 않으므로,
    /// 남기면 장기 사용 시 파일과 라운드당 처리 비용만 커진다.
    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = JournalFile {
            schema_version: JOURNAL_SCHEMA_VERSION,
            entries: self
                .entries
                .iter()
                .filter(|e| !e.restored)
                .cloned()
                .collect(),
            respawn_hits_ms: self.respawn_hits_ms.clone(),
        };
        let text = serde_json::to_string_pretty(&file)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let tmp = unique_tmp(path);
        // rename 전 fsync: 전원 손실 시 tmp만 남고 저널이 비어 자가치유되는
        // 경우를 줄인다 (디렉터리 fsync까지는 하지 않음).
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let result = f.write_all(text.as_bytes()).and_then(|()| f.sync_all());
        drop(f);
        let result = result.and_then(|()| std::fs::rename(&tmp, path));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn pending(&self) -> Vec<&JournalEntry> {
        self.entries.iter().filter(|e| !e.restored).collect()
    }

    /// 죽은 세대(이전 프로세스)의 미복원 항목을 정리한다.
    ///
    /// pid·시작시각 펜스(I09)상 현 프로세스가 복원할 수 없으므로,
    /// `NotOwned`로 종료한다. `restore_all`이 재시작 뒤에 내놓을 판정과
    /// 동일하므로 보고 의미가 바뀌지 않고, 저널이 세대마다 커지는 것을
    /// 막는다. 반환된 보고는 호출자가 최종 복원 보고에 합친다.
    ///
    /// 다른 PID의 항목은 그 프로세스가 죽었다고 확인된 때(`live_pids`에
    /// 없음)만 닫는다. 살아 있는 다른 카카오톡의 기록이나 생존을 모르는
    /// (`None`) 기록을 닫으면 숨긴 창을 되돌릴 근거가 사라진다 (ISSUE-039).
    pub fn retire_stale_generations(
        &mut self,
        current_pid: u32,
        current_process_start: u64,
        live_pids: Option<&std::collections::HashSet<i64>>,
    ) -> Vec<RestoreRecord> {
        if current_pid == 0 || current_process_start == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for entry in self.entries.iter_mut().filter(|e| !e.restored) {
            if entry.pid == current_pid && entry.process_start == current_process_start {
                continue;
            }
            let owner_dead = live_pids.is_some_and(|live| !live.contains(&i64::from(entry.pid)));
            if entry.pid != current_pid && !owner_dead {
                continue;
            }
            entry.restored = true;
            out.push(RestoreRecord {
                hwnd: entry.hwnd,
                status: RestoreStatus::NotOwned,
                detail: "stale generation retired (pid or process-start mismatch)".to_string(),
            });
        }
        out
    }

    /// 현재 대상의 것이 아니어서 이번 복원이 처리하지 못한 항목 수.
    pub fn unresolved_for(&self, current_pid: u32, current_process_start: u64) -> usize {
        self.entries
            .iter()
            .filter(|e| {
                !e.restored && (e.pid != current_pid || e.process_start != current_process_start)
            })
            .count()
    }

    /// 숨기기 직전 상태 기록. 이미 기록된 창은 첫 스냅샷 유지(R06).
    /// 반환값: 새로 기록했으면 true, 기존 항목이면 false.
    ///
    /// 중복 판정에는 프로세스 세대가 포함된다: 같은 `(hwnd, pid)`라도
    /// `process_start`가 다르면 다른 세대의 다른 창 재사용으로 보고 새로
    /// 기록한다. 세대 구분 없이 덮으면 현 세대의 은닉이 구세대 항목에 묶여
    /// 이후 복원 펜스에 걸린다.
    pub fn record_hide(
        &mut self,
        hwnd: i64,
        pid: u32,
        process_start: u64,
        class_name: &str,
        was_visible: bool,
        now_ms: u64,
    ) -> bool {
        if self.entries.iter().any(|e| {
            e.hwnd == hwnd && e.pid == pid && e.process_start == process_start && !e.restored
        }) {
            return false;
        }
        self.entries.push(JournalEntry {
            hwnd,
            pid,
            process_start,
            class_name: class_name.to_string(),
            window_stamp: None,
            owner: None,
            was_visible,
            hidden_at_ms: now_ms,
            restored: false,
        });
        true
    }

    /// 은닉 직후 관측한 창 식별자를 같은 세대의 항목에만 묶는다.
    /// 세대를 확인하지 않고 `hwnd`만으로 찾으면, PID·HWND가 재사용된 새 창의
    /// 식별자가 죽은 세대의 항목을 덮어써 복원이 영구히 막힌다.
    pub fn bind_identity(
        &mut self,
        hwnd: i64,
        pid: u32,
        process_start: u64,
        stamp: u64,
        owner: i64,
    ) {
        if let Some(entry) = self.entries.iter_mut().find(|e| {
            e.hwnd == hwnd && e.pid == pid && e.process_start == process_start && !e.restored
        }) {
            entry.window_stamp = Some(stamp);
            entry.owner = Some(owner);
        }
    }

    /// 죽은 소유자의 항목을 정리한다.
    ///
    /// 현재 타깃도 살아있는 집합(`live_pids`)에도 없는 pid의 미복원 항목은
    /// 영원히 복원 불가하므로 (동일 pid 재사용 시에도 시작시각 펜스에 걸림),
    /// `AlreadyGone`으로 종료하고 보고한다. 소유 프로세스와 함께 창도
    /// 사라졌으므로 `AlreadyGone`이 정확하다.
    ///
    /// `live_pids` 열거 자체가 실패한 경우 호출자가 빈 결과가 아닌
    /// `None`으로 구분해 이 함수를 호출하지 않아야 한다 (오판 정리 방지).
    pub fn prune_dead_entries(
        &mut self,
        current_pid: u32,
        live_pids: &std::collections::HashSet<i64>,
    ) -> Vec<RestoreRecord> {
        let mut out = Vec::new();
        for entry in self.entries.iter_mut().filter(|e| !e.restored) {
            if entry.pid == current_pid || live_pids.contains(&(entry.pid as i64)) {
                continue;
            }
            entry.restored = true;
            out.push(RestoreRecord {
                hwnd: entry.hwnd,
                status: RestoreStatus::AlreadyGone,
                detail: "owner process exited; stale entry pruned".to_string(),
            });
        }
        out
    }

    /// 저널에 기록된 창만 복원한다. 소유권 재확인 실패 시 `NotOwned`.
    pub fn restore_all<B: Win32Backend>(
        &mut self,
        backend: &mut B,
        current_pid: u32,
        current_process_start: u64,
    ) -> Vec<RestoreRecord> {
        let mut out = Vec::new();
        for entry in self.entries.iter_mut().filter(|e| !e.restored) {
            // I09: PID·프로세스 시작시각이 바뀌면 다른 창의 번호 재사용으로 보고 복원 금지.
            if entry.pid != current_pid || entry.process_start != current_process_start {
                out.push(RestoreRecord {
                    hwnd: entry.hwnd,
                    status: RestoreStatus::NotOwned,
                    detail: "pid or process-start mismatch (handle reuse fence)".to_string(),
                });
                continue;
            }
            if !backend.is_window(entry.hwnd) {
                entry.restored = true;
                out.push(RestoreRecord {
                    hwnd: entry.hwnd,
                    status: RestoreStatus::AlreadyGone,
                    detail: "window already destroyed by owner".to_string(),
                });
                continue;
            }
            if !entry.was_visible {
                // 은닉 전부터 숨겨져 있었다: SHOWNA로 보이면 앱 상태 변경이므로 손대지 않는다.
                entry.restored = true;
                out.push(RestoreRecord {
                    hwnd: entry.hwnd,
                    status: RestoreStatus::Restored,
                    detail: "was already hidden before hide; left as-is".to_string(),
                });
                continue;
            }
            match backend.window_pid(entry.hwnd) {
                Some(pid) if pid == entry.pid => {}
                _ => {
                    out.push(RestoreRecord {
                        hwnd: entry.hwnd,
                        status: RestoreStatus::NotOwned,
                        detail: "hwnd now belongs to another pid".to_string(),
                    });
                    continue;
                }
            }
            let owned = backend.window_detail(entry.hwnd).filter(|node| {
                entry.window_stamp.is_some()
                    && backend.window_stamp(entry.hwnd) == entry.window_stamp
                    && node.class_name == entry.class_name
                    && Some(node.owner) == entry.owner
            });
            let Some(owned) = owned else {
                entry.restored = true;
                out.push(RestoreRecord {
                    hwnd: entry.hwnd,
                    status: RestoreStatus::NotOwned,
                    detail: "window instance identity missing or changed; restart KakaoTalk to reset legacy layout".into(),
                });
                continue;
            };
            if owned.visible {
                entry.restored = true;
                out.push(RestoreRecord {
                    hwnd: entry.hwnd,
                    status: RestoreStatus::Restored,
                    detail: "window already visible".to_string(),
                });
                continue;
            }
            match backend.show_window_noactivate(entry.hwnd) {
                Ok(()) => {
                    entry.restored = true;
                    out.push(RestoreRecord {
                        hwnd: entry.hwnd,
                        status: RestoreStatus::Restored,
                        detail: "SW_SHOWNA ok".to_string(),
                    });
                }
                Err(Win32Error::Gone(_)) => {
                    entry.restored = true;
                    out.push(RestoreRecord {
                        hwnd: entry.hwnd,
                        status: RestoreStatus::AlreadyGone,
                        detail: "gone during restore".to_string(),
                    });
                }
                Err(e) => {
                    out.push(RestoreRecord {
                        hwnd: entry.hwnd,
                        status: RestoreStatus::Failed,
                        detail: e.to_string(),
                    });
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_hide_keys_duplicate_check_to_process_generation() {
        let mut journal = RestoreJournal::new();
        assert!(journal.record_hide(77, 42, 100, "C", true, 1));
        // 같은 세대 중복은 거부된다 (첫 스냅샷 유지, R06).
        assert!(!journal.record_hide(77, 42, 100, "C", true, 2));
        assert_eq!(journal.pending().len(), 1);
        // PID·HWND가 같아도 세대가 다르면 다른 창의 재사용으로 보고 새로 기록한다.
        assert!(journal.record_hide(77, 42, 200, "C", true, 3));
        assert_eq!(journal.pending().len(), 2);
    }

    #[test]
    fn bind_identity_never_touches_other_generations() {
        let mut journal = RestoreJournal::new();
        assert!(journal.record_hide(77, 42, 100, "C", true, 1));
        assert!(journal.record_hide(77, 42, 200, "C", true, 2));
        // 구세대 식별자로 바인드해도 아무 항목도 바뀌지 않는다.
        journal.bind_identity(77, 42, 999, 0xABCD, 7);
        assert!(journal.pending().iter().all(|e| e.window_stamp.is_none()));
        // 현세대 바인드는 해당 항목에만 적용된다.
        journal.bind_identity(77, 42, 200, 0xABCD, 7);
        let pending = journal.pending();
        assert_eq!(pending.len(), 2);
        assert!(pending[0].window_stamp.is_none());
        assert_eq!(pending[1].window_stamp, Some(0xABCD));
        assert_eq!(pending[1].owner, Some(7));
    }
}
