//! 창 트리 스냅샷·토큰 탐색 (SRP: 읽기 전용 트리 구성과 토큰 판정만 담당).
//!
//! `hosts`/DNS·주입·원격 메모리 쓰기는 일체 수행하지 않는다.

use qt6_core::{Rect, WindowNode};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible,
};

use super::handles::{hwnd_to_i64, i64_to_hwnd, owner_of, parent_of};
use super::text::{class_name, window_text, window_text_opt};

pub(super) fn detail_of(hwnd: HWND) -> Option<WindowNode> {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut r = core::mem::zeroed();
        GetWindowRect(hwnd, &mut r).ok()?;
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        Some(WindowNode {
            hwnd: hwnd_to_i64(hwnd),
            pid,
            class_name: class_name(hwnd),
            title: window_text(hwnd),
            visible: IsWindowVisible(hwnd).as_bool(),
            rect: Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            style,
            ex_style,
            owner: owner_of(hwnd),
            parent: parent_of(hwnd),
            children: Vec::new(),
            // 채움은 스냅샷 단계에서 수행 (깊이 제한 탐색).
            has_adfit_child: Some(false),
        })
    }
}

/// 자식 HWND 목록. `EnumChildWindows` 대신 `GetWindow(GW_CHILD/GW_HWNDNEXT)`
/// 반복을 쓴다: 자식이 없는 창에 대해 콜백 열거가 실패 코드(FALSE +
/// `E_HANDLE`/`SUCCESS`)를 돌려주는 실측 동작을 피하고, 빈 목록을 정상
/// 결과(`Some(vec![])`)로 구분하기 위해서다.
pub(super) fn child_list(hwnd: HWND) -> Option<Vec<i64>> {
    use windows::Win32::UI::WindowsAndMessaging::{GW_CHILD, GW_HWNDNEXT, GetWindow};
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        let mut out = Vec::new();
        let mut cur = match GetWindow(hwnd, GW_CHILD) {
            Ok(h) => h,
            Err(_) => {
                // 자식 없음(null) 또는 열거 중 파괴. 부모 생존으로 구분한다.
                if !IsWindow(Some(hwnd)).as_bool() {
                    return None;
                }
                return Some(out);
            }
        };
        loop {
            out.push(hwnd_to_i64(cur));
            if out.len() >= 256 {
                break;
            }
            match GetWindow(cur, GW_HWNDNEXT) {
                Ok(next) => cur = next,
                Err(_) => break,
            }
        }
        Some(out)
    }
}

/// 서브트리 탐색 총 방문 상한. 비정상적으로 넓은 창 트리에서 라운드가
/// 멈추지 않도록, 초과 시 불완전(`None` → 호출자는 무조작)으로 보고한다.
pub const MAX_SUBTREE_VISITS: usize = 8192;

pub(super) fn subtree_title_match(
    hwnd: HWND,
    token: &str,
    depth: usize,
    budget: &mut usize,
) -> Option<bool> {
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    // 읽기 실패·타임아웃은 불완전이다 (`?`로 `None` 전파). 빈 문자열로 취급해
    // 다음 자식으로 넘어가면 토큰을 놓친다.
    let text = window_text_opt(hwnd)?;
    if text.contains(token) {
        return Some(true);
    }
    if depth == 0 {
        // 최대 깊이 노드의 제목도 검사한다: 이전에는 검사 없이 `Some(false)`를
        // 돌려줘, 한 겹만 깊어져도 광고 토큰을 `없음`으로 오보고했다 (미차단).
        return Some(false);
    }
    let kids = child_list(hwnd)?;
    for kid in kids.iter().take(256) {
        match subtree_title_match(i64_to_hwnd(*kid), token, depth - 1, budget) {
            Some(true) => return Some(true),
            None => return None,
            Some(false) => {}
        }
    }
    Some(false)
}
