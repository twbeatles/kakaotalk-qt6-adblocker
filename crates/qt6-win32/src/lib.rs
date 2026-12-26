//! `qt6-win32`: Win32 관찰·안전 액션 어댑터.

pub mod api;
pub mod desktop;
pub mod fake;
#[cfg(windows)]
pub mod hook;
#[cfg(windows)]
pub mod process;
#[cfg(windows)]
pub mod real;
#[cfg(windows)]
pub mod signature;
#[cfg(windows)]
pub mod single_instance;
pub mod snapshot;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
pub mod tray;

pub use api::{Win32Backend, Win32Error};
pub use desktop::ensure_default_desktop;
pub use fake::FakeWin32;
#[cfg(windows)]
pub use hook::{WinEvent, WinEventHook, dropped_count, run_message_pump, spawn_hook_thread};
#[cfg(windows)]
pub use process::{
    KAKAO_QT6_EXE, KNOWN_COMPETING_MUTATORS, PidWatch, find_conflicting_mutators,
    image_path_of_pid, is_process_alive, kakaotalk_ui_pids, process_ids, process_start_time,
    session_id_of_pid, try_process_ids,
};
#[cfg(windows)]
pub use real::{RealWin32, find_pids_by_name};
#[cfg(windows)]
pub use signature::{embedded_signature_is_valid, embedded_signature_signer};
#[cfg(windows)]
pub use single_instance::{
    ALREADY_RUNNING_BODY, ALREADY_RUNNING_TITLE, AlreadyRunning, ConfigMutex, InstanceMutex,
    MutexScope, notify_already_running, show_message_box,
};
pub use snapshot::{
    ADFIT_TOKEN, MAX_CHILD_DEPTH, MAX_CHILD_LINKS, MAX_TOP_WINDOWS, SnapshotBuilder, SnapshotStats,
    collect_snapshot, collect_snapshot_with_token,
};
#[cfg(windows)]
pub use startup::{
    StartupState, delete_run_command, effective_startup_state, ensure_startup_approved_enabled,
    get_run_command, known_downloads_dir, probe_run_key_readable, probe_run_key_writable,
    run_command_exe, same_executable, set_run_command, startup_state_for_current_exe,
    startup_status_line,
};
#[cfg(windows)]
pub use tray::{
    NotifyLevel, PURGE_CONFIRM_BODY, TrayCommand, TrayHandle, TraySnapshot, TrayVisual,
    purge_requested, quit_requested, set_end_session_handler, set_tray_snapshot, shell_open,
    signal_running_instance, status_headline, tray_menu_lines, tray_status_balloon, tray_tooltip,
    tray_visual,
};
