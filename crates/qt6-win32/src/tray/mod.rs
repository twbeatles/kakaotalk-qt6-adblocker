//! 트레이 상주 아이콘 (Windows 전용, raw Win32, 외부 의존성 없음).
//!
//! 메시지 전용 창 + `Shell_NotifyIconW`로 트레이 아이콘을 등록하고,
//! 우클릭 메뉴 명령을 채널로 전달한다. 실제 판정·적용은 호출자(watch 루프)가
//! 수행한다. 아이콘은 실행 파일에 내장된 첫 번째 아이콘을 쓰고,
//! 없으면 시스템 기본 아이콘으로 대체한다.
//!
//! 하위 모듈 (SRP):
//! - `command`: 메뉴 ID + `TrayCommand`
//! - `status`: 스냅샷·툴팁·메뉴 헤더 렌더링 (Win32 없음, 단위 테스트)
//! - `shell`: 외부 열기·셸 준비 대기·아이콘 재시도

#![cfg(windows)]

pub mod command;
pub mod shell;
pub mod status;

use std::sync::Mutex;
use std::time::Duration;

use crossbeam_channel::{bounded, Receiver, Sender};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ExtractIconW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, NOTIFYICONDATAW_0,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub use command::TrayCommand;
pub use shell::shell_open;
pub use status::{tray_menu_lines, tray_tooltip, TraySnapshot};

use command::{
    MENU_APPLY_ONCE, MENU_CHECK_UPDATE, MENU_OPEN_LOGS, MENU_OPEN_RELEASES, MENU_QUIT,
    MENU_RESET_FAILURES, MENU_RESTORE, MENU_STARTUP, MENU_STATUS, MENU_TOGGLE_ENABLED,
};

const WM_TRAYICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1;

static TRAY_TX: Mutex<Option<Sender<TrayCommand>>> = Mutex::new(None);
static TRAY_SNAPSHOT: Mutex<TraySnapshot> = Mutex::new(TraySnapshot {
    enabled: false,
    startup: false,
    hook_degraded: false,
    rounds: 0,
    confirmed_ads: 0,
    hidden_total: 0,
    restore_failures: 0,
    main_missing: false,
    last_status: String::new(),
});

/// watch 루프가 매 틱 채우는 표시 스냅샷. 메뉴 팝업 시 읽는다.
pub fn set_tray_snapshot(snapshot: TraySnapshot) {
    if let Ok(mut slot) = TRAY_SNAPSHOT.lock() {
        *slot = snapshot;
    }
}

fn send_cmd(cmd: TrayCommand) {
    if let Ok(slot) = TRAY_TX.lock() {
        if let Some(tx) = slot.as_ref() {
            let _ = tx.try_send(cmd);
        }
    }
}

fn copy_utf16_trunc(dst: &mut [u16], text: &str) {
    let mut len = 0;
    for ch in text.encode_utf16() {
        if len + 1 >= dst.len() {
            break;
        }
        dst[len] = ch;
        len += 1;
    }
    dst[len] = 0;
    for slot in dst.iter_mut().skip(len + 1) {
        *slot = 0;
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAYICON => {
            let mouse = lparam.0 as u32;
            if mouse == WM_RBUTTONUP {
                show_menu(hwnd);
            } else if mouse == WM_LBUTTONDBLCLK {
                send_cmd(TrayCommand::ShowStatus);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if let Some(cmd) = TrayCommand::from_id(id) {
                send_cmd(cmd);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn append_item(menu: HMENU, id: usize, text: &str, checked: bool, enabled: bool) {
    unsafe {
        let mut flags = MF_STRING;
        if checked {
            flags |= MF_CHECKED;
        }
        if !enabled {
            flags |= MF_GRAYED;
        }
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = AppendMenuW(menu, flags, id, PCWSTR(wide.as_ptr()));
    }
}

fn append_sep(menu: HMENU) {
    unsafe {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    }
}

fn show_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let snapshot = TRAY_SNAPSHOT.lock().map(|s| s.clone()).unwrap_or_default();
        for line in tray_menu_lines(&snapshot) {
            append_item(menu, 0, &line, false, false);
        }
        append_sep(menu);
        append_item(menu, MENU_STATUS, "상태 보기", false, true);
        append_item(menu, MENU_APPLY_ONCE, "지금 광고 적용", false, true);
        append_item(
            menu,
            MENU_TOGGLE_ENABLED,
            if snapshot.enabled {
                "차단 끄기"
            } else {
                "차단 켜기"
            },
            false,
            true,
        );
        append_item(menu, MENU_RESTORE, "숨긴 창 복원", false, true);
        append_item(
            menu,
            MENU_STARTUP,
            "시작프로그램 등록",
            snapshot.startup,
            true,
        );
        append_item(
            menu,
            MENU_RESET_FAILURES,
            "복원 실패 초기화",
            false,
            snapshot.restore_failures > 0,
        );
        append_sep(menu);
        append_item(menu, MENU_OPEN_LOGS, "로그 폴더 열기", false, true);
        append_item(menu, MENU_OPEN_RELEASES, "GitHub 릴리스 열기", false, true);
        append_item(menu, MENU_CHECK_UPDATE, "업데이트 확인", false, true);
        append_sep(menu);
        append_item(menu, MENU_QUIT, "복원 후 종료", false, true);
        let mut cursor = Default::default();
        let _ = GetCursorPos(&mut cursor);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
    }
}

/// 트레이 아이콘 핸들. drop 시 아이콘을 제거한다.
pub struct TrayHandle {
    hwnd: HWND,
    owns_icon: bool,
    icon: HICON,
    taskbar_msg: u32,
    tip: Mutex<String>,
}

impl TrayHandle {
    /// 트레이 아이콘 등록. 두 번째 반환값으로 메뉴 명령을 받는다.
    ///
    /// 로그인 직후 탐색기 미준비를 흡수한다: 셸 대기(최대 5초) 후
    /// `NIM_ADD`를 지수 백오프로 재시도하고, 그래도 안 되면 헤드리스로
    /// 계속하라는 `Err`를 돌려준다 (호출자는 관찰을 멈추지 않는다).
    pub fn install(tooltip: &str) -> Result<(Self, Receiver<TrayCommand>), String> {
        unsafe {
            if !shell::shell_tray_present() {
                let _ =
                    shell::wait_for_shell_ready(Duration::from_secs(5), Duration::from_millis(250));
            }
            let instance: windows::Win32::Foundation::HINSTANCE = GetModuleHandleW(None)
                .map(|m| windows::Win32::Foundation::HINSTANCE(m.0))
                .unwrap_or_default();
            let class = w!("KakaoTalkQt6AdBlockerTray");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            // 이미 등록돼 있으면 무시하고 창 생성으로 진행한다.
            let _ = RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance),
                None,
            )
            .map_err(|e| format!("tray window failed: {e}"))?;

            // 실행 파일 내장 아이콘 우선, 없으면 시스템 기본 아이콘.
            let mut owns_icon = false;
            let icon = match load_own_icon() {
                Some(h) => {
                    owns_icon = true;
                    h
                }
                None => LoadIconW(None, IDI_APPLICATION)
                    .map_err(|e| format!("stock icon failed: {e}"))?,
            };

            let (tx, rx) = bounded::<TrayCommand>(8);
            if let Ok(mut slot) = TRAY_TX.lock() {
                *slot = Some(tx);
            }
            let taskbar_msg = RegisterWindowMessageW(w!("TaskbarCreated"));
            let handle = Self {
                hwnd,
                owns_icon,
                icon,
                taskbar_msg,
                tip: Mutex::new(tooltip.to_string()),
            };
            if let Err(error) = handle.add_with_retry(tooltip) {
                let _ = DestroyWindow(hwnd);
                if owns_icon {
                    let _ = DestroyIcon(icon);
                }
                return Err(error);
            }
            Ok((handle, rx))
        }
    }

    fn base_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE,
            uCallbackMessage: WM_TRAYICON,
            hIcon: self.icon,
            ..unsafe { std::mem::zeroed() }
        }
    }

    fn add_once(&self, tooltip: &str) -> bool {
        unsafe {
            let mut data = self.base_data();
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            copy_utf16_trunc(&mut data.szTip, tooltip);
            Shell_NotifyIconW(NIM_ADD, &data).as_bool()
        }
    }

    fn add_with_retry(&self, tooltip: &str) -> Result<(), String> {
        if self.add_once(tooltip) {
            return Ok(());
        }
        for delay in shell::nim_add_retry_delays() {
            std::thread::sleep(*delay);
            if self.add_once(tooltip) {
                return Ok(());
            }
        }
        Err("Shell_NotifyIconW(NIM_ADD) failed (explorer unavailable?)".into())
    }

    /// 툴팁 갱신. 실패는 무시한다 (관찰 도구가 트레이 때문에 죽지 않는다).
    pub fn set_tooltip(&self, tooltip: &str) {
        if let Ok(mut tip) = self.tip.lock() {
            *tip = tooltip.to_string();
        }
        unsafe {
            let mut data = self.base_data();
            data.uFlags = NIF_TIP;
            copy_utf16_trunc(&mut data.szTip, tooltip);
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// 상태 풍선 알림. 실패는 무시한다.
    pub fn notify(&self, title: &str, body: &str) {
        unsafe {
            let mut data = self.base_data();
            data.uFlags = NIF_INFO;
            data.Anonymous = NOTIFYICONDATAW_0 { uTimeout: 10 };
            copy_utf16_trunc(&mut data.szInfo, body);
            copy_utf16_trunc(&mut data.szInfoTitle, title);
            data.dwInfoFlags = NIIF_INFO;
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// 대기 중인 트레이·메뉴 메시지를 비차단으로 펌프한다.
    /// watch 루프의 매 반복에서 호출한다 (같은 스레드).
    /// 탐색기 재시작(`TaskbarCreated`)에는 아이콘을 다시 등록한다.
    pub fn pump(&self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(self.hwnd), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == self.taskbar_msg && self.taskbar_msg != 0 {
                    let tip = self.tip.lock().map(|t| t.clone()).unwrap_or_default();
                    let _ = self.add_once(&tip);
                } else {
                    let _ = TranslateMessage(&msg);
                    let _ = DispatchMessageW(&msg);
                }
            }
        }
    }
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        unsafe {
            let mut data = self.base_data();
            data.uFlags = NIF_MESSAGE;
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            let _ = DestroyWindow(self.hwnd);
            if self.owns_icon {
                let _ = DestroyIcon(self.icon);
            }
        }
        if let Ok(mut slot) = TRAY_TX.lock() {
            *slot = None;
        }
    }
}

/// 실행 파일의 첫 번째 내장 아이콘. 없으면 `None`.
fn load_own_icon() -> Option<HICON> {
    use std::os::windows::ffi::OsStrExt as _;
    unsafe {
        let exe = std::env::current_exe().ok()?;
        let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        let n = ExtractIconW(None, PCWSTR(wide.as_ptr()), 0);
        if n.0.is_null() || n.0 as usize <= 1 {
            None
        } else {
            Some(n)
        }
    }
}
