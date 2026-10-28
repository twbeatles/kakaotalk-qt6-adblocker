//! 프로세스 식별·생존 확인 (참조 저장소 `kakao-win32/src/process.rs` 이식).
//!
//! 원본: `D:\twbeatles-repos\kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-win32/src/process.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 대상 exe명을 `KakaoTalkUI.exe`로, 생성시각·이미지경로 조회 추가,
//! `i64` PID 유지(참조 저장소와 동일).

#![cfg(windows)]

use std::collections::HashSet;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

const STILL_ACTIVE: u32 = 259;

/// Qt6 카카오톡 메인 프로세스 이미지명.
pub const KAKAO_QT6_EXE: &str = "KakaoTalkUI.exe";

/// 알려진 경쟁 뮤테이터(구버전 차단기) 이미지명.
///
/// 같은 광고 창을 동시에 조작하면 복원 소유권이 깨진다(I15).
/// 문서화된 전임 제품만 열거한다; 미지의 차단기는 탐지 한계로 남는다.
pub const KNOWN_COMPETING_MUTATORS: &[&str] = &["KakaoTalkLayoutAdBlocker_v11.exe"];

/// 실행 중인 경쟁 뮤테이터 `(pid, 이미지명)` 목록. 자기 자신은 제외한다.
pub fn find_conflicting_mutators(self_pid: u32) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    for name in KNOWN_COMPETING_MUTATORS {
        for pid in process_ids(name) {
            if pid > 0 && pid <= u32::MAX as i64 && pid as u32 != self_pid {
                out.push((pid, name.to_string()));
            }
        }
    }
    out.sort();
    out
}

pub fn is_process_alive(pid: i64) -> bool {
    if pid <= 0 || pid > u32::MAX as i64 {
        return false;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) else {
            return false;
        };
        let mut exit_code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut exit_code).is_ok();
        let _ = CloseHandle(handle);
        ok && exit_code == STILL_ACTIVE
    }
}

/// 고정 PID 집합의 생존 여부를 한 번씩 연 핸들로 확인한다.
///
/// 핸들을 쥐고 있으면 프로세스 객체가 유지되므로, 재활용된 PID를
/// 원래 카카오톡으로 오인하지 않는다 (I03/I09).
#[derive(Default)]
pub struct PidWatch {
    pids: Vec<i64>,
    /// 열기에 실패한 PID는 `None`: 절대 살아있다고 보고하지 않는다.
    handles: Vec<Option<HANDLE>>,
}

impl PidWatch {
    /// 정확히 `pids`만 감시한다. 이전 집합은 재사용하지 않는다.
    pub fn watch(&mut self, pids: &[i64]) {
        let mut sorted = pids.to_vec();
        sorted.sort_unstable();
        if sorted == self.pids {
            return;
        }
        self.close_all();
        self.handles = sorted.iter().map(|&pid| open_for_query(pid)).collect();
        self.pids = sorted;
    }

    /// 하나 이상 감시 중이고 전부가 아직 실행 중이면 true.
    pub fn all_alive(&self) -> bool {
        !self.handles.is_empty()
            && self
                .handles
                .iter()
                .all(|handle| handle.is_some_and(handle_is_running))
    }

    fn close_all(&mut self) {
        for handle in self.handles.drain(..).flatten() {
            let _ = unsafe { CloseHandle(handle) };
        }
        self.pids.clear();
    }
}

impl Drop for PidWatch {
    fn drop(&mut self) {
        self.close_all();
    }
}

fn open_for_query(pid: i64) -> Option<HANDLE> {
    if pid <= 0 || pid > u32::MAX as i64 {
        return None;
    }
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) }.ok()
}

fn handle_is_running(handle: HANDLE) -> bool {
    let mut exit_code = 0u32;
    unsafe { GetExitCodeProcess(handle, &mut exit_code) }.is_ok() && exit_code == STILL_ACTIVE
}

/// `KakaoTalkUI.exe` PID 집합.
pub fn kakaotalk_ui_pids() -> HashSet<i64> {
    process_ids(KAKAO_QT6_EXE)
}

pub fn process_ids(image_name: &str) -> HashSet<i64> {
    try_process_ids(image_name).unwrap_or_default()
}

/// "일치 프로세스 없음"(Some)과 "열거 실패"(None)를 구분한다.
/// `--self-check`에서 '카카오톡 미실행'은 진단 실패가 아니다.
pub fn try_process_ids(image_name: &str) -> Option<HashSet<i64>> {
    let mut pids = HashSet::new();
    let normalized = image_name.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Some(pids);
    }
    let target_utf16: Vec<u16> = normalized.encode_utf16().collect();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    let Ok(snapshot) = snapshot else {
        return None;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while ok {
        if eq_wide_ascii_case(&entry.szExeFile, &target_utf16) {
            pids.insert(i64::from(entry.th32ProcessID));
        }
        ok = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    let _ = unsafe { CloseHandle(snapshot) };
    Some(pids)
}

fn eq_wide_ascii_case(buf: &[u16], target: &[u16]) -> bool {
    let end = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
    let name = String::from_utf16_lossy(&buf[..end]);
    let target = String::from_utf16_lossy(target);
    name.eq_ignore_ascii_case(&target)
}

/// 프로세스 생성시각(FILETIME u64). 핸들 재사용 펜스(I09)용.
pub fn process_start_time(pid: u32) -> Option<u64> {
    use windows::Win32::System::Threading::GetProcessTimes;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut create = Default::default();
        let mut _exit = Default::default();
        let mut _kernel = Default::default();
        let mut _user = Default::default();
        let ok = GetProcessTimes(handle, &mut create, &mut _exit, &mut _kernel, &mut _user).is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return None;
        }
        Some(((create.dwHighDateTime as u64) << 32) | (create.dwLowDateTime as u64))
    }
}

/// 프로세스 실행 이미지 전체 경로.
pub fn image_path_of_pid(pid: u32) -> Option<String> {
    use windows::Win32::System::ProcessStatus::GetModuleFileNameExW;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let len = GetModuleFileNameExW(Some(handle), None, &mut buf);
        let _ = CloseHandle(handle);
        if len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}
