//! `qt6-engine`: 관찰→판정→적용→복원 상태 기계.

pub mod gate;
pub mod journal;
pub mod state;
pub mod verifier;

pub use gate::{GateContext, GateVerdict, decide};
pub use journal::{
    JournalEntry, MAX_RESPAWN_HITS, RESPAWN_TRIP_COUNT, RESPAWN_WINDOW_MS, RestoreJournal,
    RestoreRecord, RestoreStatus,
};
pub use state::{ActionRecord, ApplyOutcome, DEBOUNCE_MS, Engine, MAX_ACTION_LOG, ShadowRow};
pub use verifier::{ProcessInfo, TargetVerifier, VerifiedTarget, VerifyError, sha256_file_hex};
