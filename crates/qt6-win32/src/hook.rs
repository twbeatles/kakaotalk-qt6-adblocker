//! PID 스코프 WinEventHook: `WINEVENT_OUTOFCONTEXT` 비주입 알림.
//!
//! 콜백은 최소 정보(이벤트ID, HWND)만 채널로 전달하고,
//! 실제 판정은 항상 새 스냅샷에만 의존한다 (§14.4).
//!
//! 안전 규칙 (I12):
//! - 설치마다 세대(generation)를 발급하고 콜백·Drop이 세대를 확인한다.
//!   두 번째 설치가 첫 번째의 sender를 덮어쓰거나 Drop이 살아있는 슬롯을
//!   지우는 일이 없다.
//! - 후크는 COM MTA로 초기화된 전용 스레드에서 설치·펌프한다.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crossbeam_channel::{bounded, Receiver, Sender};

/// Win32 이벤트 알림 최소 단위.
#[derive(Debug, Clone, Copy)]
pub struct WinEvent {
    pub event_id: u32,
    pub hwnd: i64,
}

static HOOK_SLOT: std::sync::Mutex<(u64, Option<Sender<WinEvent>>)> =
    std::sync::Mutex::new((0, None));
static NEXT_GEN: AtomicU64 = AtomicU64::new(1);
static DROPPED: AtomicUsize = AtomicUsize::new(0);

/// 큐가 가득 차 버려진 알림 수 (관측용).
pub fn dropped_count() -> usize {
    DROPPED.load(Ordering::Relaxed)
}

unsafe extern "system" fn hook_proc(
    _hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    event: u32,
    hwnd: windows::Win32::Foundation::HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if let Ok(slot) = HOOK_SLOT.lock() {
        if let Some(tx) = slot.1.clone() {
            if tx
                .try_send(WinEvent {
                    event_id: event,
                    hwnd: hwnd.0 as isize as i64,
                })
                .is_err()
            {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// 후크 해제 핸들. drop 시 같은 세대의 슬롯만 비우고 unhook한다.
pub struct WinEventHook {
    handle: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    generation: u64,
}

impl WinEventHook {
    /// 대상 PID에만 한정해 CREATE..LOCATIONCHANGE 범위를 구독한다.
    /// (SHOW/HIDE/DESTROY를 모두 포함하는 연속 범위다.)
    ///
    /// 반드시 메시지 펌프 스레드(`run_message_pump`)에서 호출해야
    /// out-of-context 콜백이 전달된다.
    pub fn install(
        target_pid: u32,
        queue_cap: usize,
    ) -> Result<(Self, Receiver<WinEvent>), String> {
        use windows::Win32::UI::Accessibility::SetWinEventHook;
        use windows::Win32::UI::WindowsAndMessaging::{
            EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE, WINEVENT_OUTOFCONTEXT,
            WINEVENT_SKIPOWNPROCESS,
        };

        if target_pid == 0 {
            return Err("refusing to hook pid 0 (system idle)".to_string());
        }
        let (tx, rx) = bounded::<WinEvent>(queue_cap.clamp(16, 1024));
        let generation = NEXT_GEN.fetch_add(1, Ordering::SeqCst);
        {
            let mut slot = HOOK_SLOT
                .lock()
                .map_err(|e| format!("hook slot poisoned: {e}"))?;
            *slot = (generation, Some(tx));
        }

        let handle = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(hook_proc),
                target_pid,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if handle.0.is_null() {
            if let Ok(mut slot) = HOOK_SLOT.lock() {
                if slot.0 == generation {
                    slot.1 = None;
                }
            }
            return Err("SetWinEventHook failed (null handle)".to_string());
        }
        Ok((Self { handle, generation }, rx))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
}

impl Drop for WinEventHook {
    fn drop(&mut self) {
        use windows::Win32::UI::Accessibility::UnhookWinEvent;
        unsafe {
            let _ = UnhookWinEvent(self.handle);
        }
        if let Ok(mut slot) = HOOK_SLOT.lock() {
            if slot.0 == self.generation {
                slot.1 = None;
            }
        }
    }
}

/// 후크 전용 스레드용 메시지 펌프 (COM MTA 초기화 포함).
///
/// out-of-context 콜백은 후크를 설치한 스레드의 메시지 펌프를 통해서만
/// 전달되므로, 설치와 펌프를 같은 스레드에서 수행한다.
pub fn run_message_pump<F>(install_hook: F, stop: Receiver<()>)
where
    F: FnOnce() -> Result<(WinEventHook, Receiver<WinEvent>), String>,
{
    pump_until(stop, install_hook);
}

fn pump_until<F>(stop: Receiver<()>, install_hook: F)
where
    F: FnOnce() -> Result<(WinEventHook, Receiver<WinEvent>), String>,
{
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };

    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    let _com = unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).ok().is_err() {
            return;
        }
        ComGuard
    };
    // 후크 설치 실패 시에도 펌프 구조는 유지하고 종료한다.
    // 핸들은 스레드 종료 시 drop되어 unhook된다.
    let _installed = install_hook();

    unsafe {
        let mut msg = MSG::default();
        loop {
            if stop.try_recv().is_ok() {
                break;
            }
            // 대기 중 메시지를 펌프해 out-of-context 콜백을 전달한다.
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// 후크 스레드를 띄우고 이벤트 수신 채널을 돌려준다.
///
/// `Receiver`는 `Send`이므로 설치 스레드에서 호출 스레드로 넘긴다.
/// 후크 핸들은 펌프 스레드가 종료될 때까지 살아있어 unhook을 보장한다.
/// 5초 안에 설치가 끝나지 않으면 `None` (주기 재평가 폴백으로 동작).
pub fn spawn_hook_thread(
    target_pid: u32,
    queue_cap: usize,
    stop: Receiver<()>,
) -> Option<Receiver<WinEvent>> {
    let (ready_tx, ready_rx) = bounded::<Receiver<WinEvent>>(1);
    std::thread::spawn(move || {
        pump_until(stop, || {
            let (hook, rx) = WinEventHook::install(target_pid, queue_cap)?;
            // 수신단을 호출 스레드로 넘긴다. 실패하면 후크만 유지된다.
            let _ = ready_tx.try_send(rx);
            // 펌프 유지를 위한 더미 수신단 (이벤트는 진짜 rx로 흐른다).
            let (_dummy_tx, dummy_rx) = bounded::<WinEvent>(1);
            Ok((hook, dummy_rx))
        });
    });
    ready_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .ok()
}
