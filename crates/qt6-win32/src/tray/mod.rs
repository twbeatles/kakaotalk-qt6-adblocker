//! 트레이 상주 아이콘 (Windows 전용, raw Win32, 외부 의존성 없음).
//!
//! 숨김 최상위 창 + `Shell_NotifyIconW`로 트레이 아이콘을 등록하고,
//! 우클릭 메뉴 명령을 채널로 전달한다. 실제 판정·적용은 호출자(watch 루프)가
//! 수행한다. 아이콘은 실행 파일에 내장된 아이콘을 알림 영역 크기로 쓰고,
//! 없으면 시스템 기본 아이콘으로 대체한다. 차단이 꺼져 있거나 보류 중이면
//! 회색 아이콘으로 바꿔 상태를 한눈에 보이게 한다.
//!
//! 마우스: 왼쪽 클릭 = 상태 풍선, 오른쪽 클릭 = 메뉴.
//!
//! 하위 모듈 (SRP):
//! - `command`: 메뉴 ID + `TrayCommand`
//! - `status`: 스냅샷·툴팁·메뉴 헤더 렌더링 (Win32 없음, 단위 테스트)
//! - `shell`: 외부 열기·셸 준비 대기·아이콘 재시도
//! - `icon`: 아이콘 로딩·회색 변형

#![cfg(windows)]

pub mod command;
mod icon;
pub mod menu_model;
pub mod shell;
pub mod status;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_ERROR, NIIF_INFO,
    NIIF_RESPECT_QUIET_TIME, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFY_ICON_INFOTIP_FLAGS, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    NOTIFYICONDATAW_0, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub use command::TrayCommand;
pub use menu_model::{MenuEntry, escape_menu_text, menu_entries, mnemonic};
pub use shell::shell_open;
pub use status::{
    TraySnapshot, TrayVisual, status_headline, tray_menu_lines, tray_status_balloon, tray_tooltip,
    tray_visual,
};

use crate::single_instance::ALREADY_RUNNING_TITLE;
use command::MENU_PURGE;

const WM_TRAYICON: u32 = WM_APP + 1;
/// 두 번째 실행(더블클릭)이 이미 떠 있는 상주 인스턴스에 보내는 알림.
/// 받은 쪽은 "이미 실행 중" 상태 풍선을 띄운다 (부작용 없음).
const WM_TRAY_ANNOUNCE: u32 = WM_APP + 2;
/// 새 버전 창 프로시저가 `WM_TRAY_ANNOUNCE`에 돌려주는 확인 값. 구버전 상주는
/// 이 메시지를 몰라 0을 돌려주므로, 보낸 쪽은 메시지 박스로 폴백한다 (UX-017).
const ANNOUNCE_ACK: isize = 0x4B51_4144;
/// `NIN_SELECT | NINF_KEY`: 키보드(Enter·Space)로 아이콘을 선택했다.
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const TRAY_UID: u32 = 1;
/// 아이콘이 `NOTIFYICON_VERSION_4` 콜백 형식을 쓰는가 (창 프로시저가 읽는다).
static TRAY_V4: AtomicBool = AtomicBool::new(false);
/// "기록 지우고 종료"가 확인됐는가 (종료 처리가 읽는다).
static PURGE_REQUESTED: AtomicBool = AtomicBool::new(false);

/// "기록 지우고 종료" 확인 대화상자 본문.
pub const PURGE_CONFIRM_BODY: &str = "원래 화면으로 복원한 뒤 종료하고, 이 PC에 남은 설정·로그·복원 기록과 Windows 자동 실행 등록을 지웁니다.\n\n프로그램 파일(EXE)은 지우지 않습니다. 계속할까요?";

/// 트레이 "기록 지우고 종료"가 확인됐는가.
pub fn purge_requested() -> bool {
    PURGE_REQUESTED.load(Ordering::SeqCst)
}
const TRAY_CLASS: PCWSTR = w!("KakaoTalkQt6AdBlockerTray");

/// 풍선 알림 수준. 실패·확인 필요 알림은 경고 아이콘으로 구분한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyLevel {
    /// 사용자 조작에 대한 응답 (메뉴 클릭 결과 등): 항상 표시한다.
    Info,
    /// 사용자가 요청하지 않은 안내 (시작·대상 종료·재시도 성공 등).
    /// Windows의 조용한 시간(`NIIF_RESPECT_QUIET_TIME`)에는 표시하지 않는다.
    Background,
    Warning,
    Error,
}

impl NotifyLevel {
    pub fn flags(self) -> NOTIFY_ICON_INFOTIP_FLAGS {
        match self {
            NotifyLevel::Info => NIIF_INFO,
            NotifyLevel::Background => NIIF_INFO | NIIF_RESPECT_QUIET_TIME,
            NotifyLevel::Warning => NIIF_WARNING,
            NotifyLevel::Error => NIIF_ERROR,
        }
    }
}

/// 이미 실행 중인 상주 인스턴스의 트레이 창에 "다시 실행됨"을 알린다.
///
/// 더블클릭으로 다시 실행한 사용자에게 CLI 안내가 담긴 메시지 박스 대신
/// 기존 아이콘의 상태 풍선을 보여주기 위함이다. 상대가 확인 값을 돌려줄
/// 때만 `true`다: 트레이 창이 없거나(트레이 설치 전), 응답이 없거나(3초),
/// 이 메시지를 모르는 구버전이면 `false` → 호출자가 메시지 박스로 안내한다.
pub fn signal_running_instance() -> bool {
    unsafe {
        let Ok(hwnd) = FindWindowW(TRAY_CLASS, PCWSTR::null()) else {
            return false;
        };
        if hwnd.0.is_null() {
            return false;
        }
        let mut reply = 0usize;
        let sent = SendMessageTimeoutW(
            hwnd,
            WM_TRAY_ANNOUNCE,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            3000,
            Some(&mut reply),
        );
        sent.0 != 0 && reply as isize == ANNOUNCE_ACK
    }
}

static TRAY_TX: Mutex<Option<Sender<TrayCommand>>> = Mutex::new(None);
/// 탐색기 재시작 알림(`TaskbarCreated`) 메시지 번호. 창 프로시저가 비교한다.
static TASKBAR_MSG: AtomicU32 = AtomicU32::new(0);
/// 탐색기 재시작 후 아이콘 재등록 요청 (창 프로시저 → `pump`).
static READD_ICON: AtomicBool = AtomicBool::new(false);
/// "복원 후 종료" 클릭. 채널과 별도로 남겨, 긴 대기 중인 호출자도
/// 메뉴 루프를 거치지 않고 확인할 수 있게 한다.
static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);
/// 로그오프·종료(`WM_ENDSESSION`) 시 반환 전에 실행할 정리 작업.
/// 이 메시지에서 돌아가면 OS가 프로세스를 끝내므로 동기로 실행한다.
static END_SESSION_HANDLER: Mutex<Option<fn()>> = Mutex::new(None);

/// 로그오프·시스템 종료 시 호출할 정리 함수를 등록한다.
pub fn set_end_session_handler(handler: fn()) {
    if let Ok(mut slot) = END_SESSION_HANDLER.lock() {
        *slot = Some(handler);
    }
}

/// 트레이 "복원 후 종료"가 눌렸는가.
pub fn quit_requested() -> bool {
    QUIT_REQUESTED.load(Ordering::SeqCst)
}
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
    layout_mode: false,
    layout_active: false,
    update_available: None,
    waiting: false,
    suspended: false,
    notice: None,
    version: String::new(),
});

/// watch 루프가 매 틱 채우는 표시 스냅샷. 메뉴 팝업 시 읽는다.
pub fn set_tray_snapshot(snapshot: TraySnapshot) {
    if let Ok(mut slot) = TRAY_SNAPSHOT.lock() {
        *slot = snapshot;
    }
}

fn send_cmd(cmd: TrayCommand) {
    if let Ok(slot) = TRAY_TX.lock()
        && let Some(tx) = slot.as_ref()
    {
        let _ = tx.try_send(cmd);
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
            // 버전 4: LOWORD(lParam)=이벤트, wParam=표시 좌표. 버전 0: lParam=마우스 메시지.
            let event = (lparam.0 as u32) & 0xFFFF;
            if TRAY_V4.load(Ordering::Relaxed) {
                match event {
                    // 오른쪽 클릭·Shift+F10·메뉴 키.
                    WM_CONTEXTMENU => show_menu(hwnd, Some(anchor_point(wparam.0))),
                    // 왼쪽 클릭·키보드 Enter/Space.
                    NIN_SELECT | NIN_KEYSELECT => send_cmd(TrayCommand::ShowStatus),
                    _ => {}
                }
            } else if event == WM_RBUTTONUP {
                show_menu(hwnd, None);
            } else if event == WM_LBUTTONUP {
                // 왼쪽 클릭: 상태 풍선 (과거에는 더블클릭만 반응해 클릭이 무시된
                // 것처럼 보였다).
                send_cmd(TrayCommand::ShowStatus);
            }
            LRESULT(0)
        }
        WM_TRAY_ANNOUNCE => {
            send_cmd(TrayCommand::AnnounceRunning);
            LRESULT(ANNOUNCE_ACK)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id == MENU_PURGE {
                if confirm_purge(hwnd) {
                    PURGE_REQUESTED.store(true, Ordering::SeqCst);
                    QUIT_REQUESTED.store(true, Ordering::SeqCst);
                    send_cmd(TrayCommand::Quit);
                }
            } else if let Some(cmd) = TrayCommand::from_id(id) {
                if cmd == TrayCommand::Quit {
                    QUIT_REQUESTED.store(true, Ordering::SeqCst);
                }
                send_cmd(cmd);
            }
            LRESULT(0)
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                let handler = END_SESSION_HANDLER.lock().ok().and_then(|slot| *slot);
                if let Some(handler) = handler {
                    handler();
                }
            }
            LRESULT(0)
        }
        _ if msg != 0 && msg == TASKBAR_MSG.load(Ordering::Relaxed) => {
            READD_ICON.store(true, Ordering::SeqCst);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// [`menu_model::menu_entries`]를 팝업 메뉴로 그린다.
///
/// `anchor`는 `NOTIFYICON_VERSION_4`가 알려준 표시 위치(키보드로 연 경우 포함).
/// 없으면 커서 위치에 연다.
fn show_menu(hwnd: HWND, anchor: Option<(i32, i32)>) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let snapshot = TRAY_SNAPSHOT.lock().map(|s| s.clone()).unwrap_or_default();
        for entry in menu_model::menu_entries(&snapshot) {
            match entry {
                MenuEntry::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                MenuEntry::Header(text) => {
                    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
                    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(wide.as_ptr()));
                }
                MenuEntry::Item {
                    id,
                    label,
                    checked,
                    default,
                } => {
                    let flags = if checked {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    let wide: Vec<u16> = label.encode_utf16().chain([0]).collect();
                    let _ = AppendMenuW(menu, flags, id, PCWSTR(wide.as_ptr()));
                    if default {
                        let _ = SetMenuDefaultItem(menu, id as u32, 0);
                    }
                }
            }
        }
        let (x, y) = anchor.unwrap_or_else(|| {
            let mut cursor = Default::default();
            let _ = GetCursorPos(&mut cursor);
            (cursor.x, cursor.y)
        });
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, x, y, Some(0), hwnd, None);
        // 메뉴 바깥 클릭으로 닫히게 한다. 없으면 한 번 더 눌러야 닫힌다.
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
}

/// `NOTIFYICON_VERSION_4` 콜백의 `wParam`(메뉴 표시 기준 좌표, 부호 있는 16비트 x·y).
pub fn anchor_point(wparam: usize) -> (i32, i32) {
    let x = (wparam & 0xFFFF) as u16 as i16 as i32;
    let y = ((wparam >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

/// "기록 지우고 종료" 확인. 되돌릴 수 없으므로 기본 버튼은 [아니요]다.
fn confirm_purge(hwnd: HWND) -> bool {
    let title: Vec<u16> = ALREADY_RUNNING_TITLE.encode_utf16().chain([0]).collect();
    let body: Vec<u16> = PURGE_CONFIRM_BODY.encode_utf16().chain([0]).collect();
    let answer = unsafe {
        MessageBoxW(
            Some(hwnd),
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    answer == IDYES
}

/// 트레이 아이콘 핸들. drop 시 아이콘을 제거한다.
pub struct TrayHandle {
    hwnd: HWND,
    owns_icon: bool,
    icon: HICON,
    /// 차단 꺼짐·보류용 회색 아이콘 (생성 실패 시 `None` → 원본 사용).
    gray: Option<HICON>,
    /// 현재 회색 아이콘을 표시 중인가.
    inactive: AtomicBool,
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
            let class = TRAY_CLASS;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            // 이미 등록돼 있으면 무시하고 창 생성으로 진행한다.
            let _ = RegisterClassExW(&wc);
            // 메시지 전용 창(HWND_MESSAGE)은 브로드캐스트를 받지 못한다.
            // `WM_ENDSESSION`(로그오프 정리)과 `TaskbarCreated`(탐색기 재시작 후
            // 아이콘 재등록)를 받으려면 보이지 않는 최상위 창이어야 한다.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .map_err(|e| format!("tray window failed: {e}"))?;

            // 실행 파일 내장 아이콘 우선, 없으면 시스템 기본 아이콘.
            let mut owns_icon = false;
            let icon = match icon::load_app_icon(instance) {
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
            TASKBAR_MSG.store(taskbar_msg, Ordering::Relaxed);
            QUIT_REQUESTED.store(false, Ordering::SeqCst);
            PURGE_REQUESTED.store(false, Ordering::SeqCst);
            let gray = icon::grayscale_icon(icon);
            let handle = Self {
                hwnd,
                owns_icon,
                icon,
                gray,
                inactive: AtomicBool::new(false),
                taskbar_msg,
                tip: Mutex::new(tooltip.to_string()),
            };
            if let Err(error) = handle.add_with_retry(tooltip) {
                let _ = DestroyWindow(hwnd);
                if owns_icon {
                    let _ = DestroyIcon(icon);
                }
                if let Some(gray) = gray {
                    let _ = DestroyIcon(gray);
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
            hIcon: self.current_icon(),
            ..unsafe { std::mem::zeroed() }
        }
    }

    fn current_icon(&self) -> HICON {
        match self.gray {
            Some(gray) if self.inactive.load(Ordering::Relaxed) => gray,
            _ => self.icon,
        }
    }

    /// 아이콘 색을 상태에 맞춘다 (바뀔 때만 셸을 호출한다).
    pub fn set_visual(&self, visual: TrayVisual) {
        let inactive = visual == TrayVisual::Inactive;
        if self.inactive.swap(inactive, Ordering::Relaxed) == inactive {
            return;
        }
        unsafe {
            let mut data = self.base_data();
            data.uFlags = NIF_ICON;
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    fn add_once(&self, tooltip: &str) -> bool {
        unsafe {
            let mut data = self.base_data();
            // 버전 4는 NIF_SHOWTIP이 있어야 표준 툴팁을 보인다.
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            copy_utf16_trunc(&mut data.szTip, tooltip);
            if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                return false;
            }
            // 키보드 선택(NIN_KEYSELECT)·메뉴 키(WM_CONTEXTMENU)를 받는다.
            // 실패하면 버전 0 마우스 메시지로 계속 동작한다.
            let mut version = self.base_data();
            version.Anonymous = NOTIFYICONDATAW_0 {
                uVersion: NOTIFYICON_VERSION_4,
            };
            let v4 = Shell_NotifyIconW(NIM_SETVERSION, &version).as_bool();
            TRAY_V4.store(v4, Ordering::Relaxed);
            true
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
            data.uFlags = NIF_TIP | NIF_SHOWTIP;
            copy_utf16_trunc(&mut data.szTip, tooltip);
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// 상태 풍선 알림 (정보). 실패는 무시한다.
    pub fn notify(&self, title: &str, body: &str) {
        self.notify_with(NotifyLevel::Info, title, body);
    }

    /// 실패·확인 필요 알림 (경고 아이콘).
    pub fn warn(&self, title: &str, body: &str) {
        self.notify_with(NotifyLevel::Warning, title, body);
    }

    /// 수준을 지정한 풍선 알림. 실패는 무시한다.
    pub fn notify_with(&self, level: NotifyLevel, title: &str, body: &str) {
        unsafe {
            let mut data = self.base_data();
            data.uFlags = NIF_INFO;
            data.Anonymous = NOTIFYICONDATAW_0 { uTimeout: 10 };
            copy_utf16_trunc(&mut data.szInfo, body);
            copy_utf16_trunc(&mut data.szInfoTitle, title);
            data.dwInfoFlags = level.flags();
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
        // 브로드캐스트는 창 프로시저로 직접 전달되므로 플래그로 넘겨받는다.
        if READD_ICON.swap(false, Ordering::SeqCst) {
            let tip = self.tip.lock().map(|t| t.clone()).unwrap_or_default();
            let _ = self.add_once(&tip);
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
            if let Some(gray) = self.gray {
                let _ = DestroyIcon(gray);
            }
        }
        if let Ok(mut slot) = TRAY_TX.lock() {
            *slot = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchor_point_decodes_signed_coordinates() {
        assert_eq!(anchor_point(0x0064_00C8), (200, 100));
        // 보조 모니터가 왼쪽·위에 있으면 음수 좌표가 온다.
        assert_eq!(anchor_point(0xFFF6_FFEC), (-20, -10));
    }

    #[test]
    fn background_notices_respect_quiet_time_but_replies_do_not() {
        assert!(NotifyLevel::Background.flags().0 & NIIF_RESPECT_QUIET_TIME.0 != 0);
        assert!(NotifyLevel::Info.flags().0 & NIIF_RESPECT_QUIET_TIME.0 == 0);
        assert!(NotifyLevel::Warning.flags().0 & NIIF_RESPECT_QUIET_TIME.0 == 0);
    }

    #[test]
    fn purge_confirmation_explains_scope() {
        assert!(PURGE_CONFIRM_BODY.contains("자동 실행"));
        assert!(PURGE_CONFIRM_BODY.contains("EXE"));
    }
}
