//! 트레이 상주 아이콘 (Windows 전용, raw Win32, 외부 의존성 없음).
//!
//! 메시지 전용 창 + `Shell_NotifyIconW`로 트레이 아이콘을 등록하고,
//! 우클릭 메뉴 명령을 채널로 전달한다. 실제 판정·적용은 호출자(watch 루프)가
//! 수행한다. 아이콘은 실행 파일에 내장된 첫 번째 아이콘을 쓰고,
//! 없으면 시스템 기본 아이콘으로 대체한다.

#![cfg(windows)]

use std::sync::Mutex;

use crossbeam_channel::{bounded, Receiver, Sender};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ExtractIconW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, NOTIFYICONDATAW_0,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAYICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1;

const MENU_STATUS: usize = 1001;
const MENU_APPLY_ONCE: usize = 1002;
const MENU_RESTORE: usize = 1003;
const MENU_QUIT: usize = 1004;

/// 트레이 메뉴 명령. 수신 측은 watch 루프이며, 적용·복원은 기존 게이트를
/// 그대로 거쳐 실행된다 (메뉴 클릭 = 명시적 사용자 승인).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// 지금 한 번 적용 (검증·게이트 통과 시에만 은닉).
    ApplyOnce,
    /// 저널 소유분 복원.
    RestoreNow,
    /// 상태 풍선 표시.
    ShowStatus,
    /// 복원 후 종료.
    Quit,
}

static TRAY_TX: Mutex<Option<Sender<TrayCommand>>> = Mutex::new(None);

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
            match id {
                MENU_APPLY_ONCE => send_cmd(TrayCommand::ApplyOnce),
                MENU_RESTORE => send_cmd(TrayCommand::RestoreNow),
                MENU_STATUS => send_cmd(TrayCommand::ShowStatus),
                MENU_QUIT => send_cmd(TrayCommand::Quit),
                _ => {}
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn show_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(menu, MF_STRING, MENU_STATUS, w!("상태 보기"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_APPLY_ONCE, w!("지금 광고 적용"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_RESTORE, w!("숨긴 창 복원"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("복원 후 종료"));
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
}

impl TrayHandle {
    /// 트레이 아이콘 등록. 두 번째 반환값으로 메뉴 명령을 받는다.
    pub fn install(tooltip: &str) -> Result<(Self, Receiver<TrayCommand>), String> {
        unsafe {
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

            let (tx, rx) = bounded::<TrayCommand>(4);
            if let Ok(mut slot) = TRAY_TX.lock() {
                *slot = Some(tx);
            }
            let handle = Self {
                hwnd,
                owns_icon,
                icon,
            };
            handle.apply_tooltip(tooltip)?;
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

    fn apply_tooltip(&self, tooltip: &str) -> Result<(), String> {
        unsafe {
            let mut data = self.base_data();
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            copy_utf16_trunc(&mut data.szTip, tooltip);
            if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                Ok(())
            } else {
                Err("Shell_NotifyIconW(NIM_ADD) failed (explorer unavailable?)".into())
            }
        }
    }

    /// 툴팁 갱신. 실패는 무시한다 (관찰 도구가 트레이 때문에 죽지 않는다).
    pub fn set_tooltip(&self, tooltip: &str) {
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
    pub fn pump(&self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(self.hwnd), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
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
