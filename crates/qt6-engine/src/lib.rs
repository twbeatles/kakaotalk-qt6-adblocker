//! `qt6-engine`: 관찰→판정→적용→복원 상태 기계.

pub mod gate;
pub mod journal;
pub mod state;
pub mod verifier;

pub use gate::{decide, GateContext, GateVerdict};
pub use journal::{
    JournalEntry, RestoreJournal, RestoreRecord, RestoreStatus, MAX_RESPAWN_HITS,
    RESPAWN_TRIP_COUNT, RESPAWN_WINDOW_MS,
};
pub use state::{ActionRecord, ApplyOutcome, Engine, ShadowRow, DEBOUNCE_MS, MAX_ACTION_LOG};
pub use verifier::{sha256_file_hex, ProcessInfo, TargetVerifier, VerifiedTarget, VerifyError};
