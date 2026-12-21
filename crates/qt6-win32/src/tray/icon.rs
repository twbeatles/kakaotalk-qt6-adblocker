//! 트레이 아이콘 로딩·상태별 변형 (SRP: 아이콘 핸들 생성만 담당).
//!
//! - 실행 파일 리소스(ID 1)에서 알림 영역 크기(`SM_CXSMICON`)에 맞는 이미지를
//!   고른다. 과거 `ExtractIconW`는 32px 이미지를 돌려줘 트레이에서 축소되며
//!   흐릿했다.
//! - 차단 꺼짐·검증 보류 상태용 회색 아이콘을 런타임에 만든다 (별도 바이너리
//!   자산 없음). 실패하면 원본 아이콘을 그대로 쓴다.

use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, DIB_RGB_COLORS, DeleteObject,
    GetDC, GetDIBits, GetObjectW, ReleaseDC,
};
use windows::Win32::UI::Shell::ExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetIconInfo, GetSystemMetrics, HICON, ICONINFO, IMAGE_ICON,
    LR_DEFAULTCOLOR, LoadImageW, SM_CXSMICON, SM_CYSMICON,
};
use windows::core::PCWSTR;

/// `winresource`가 첫 아이콘에 부여하는 리소스 ID.
const APP_ICON_ID: usize = 1;

/// 실행 파일 내장 아이콘을 알림 영역 크기로 읽는다. 없으면 `None`.
pub(super) fn load_app_icon(instance: HINSTANCE) -> Option<HICON> {
    unsafe {
        let cx = GetSystemMetrics(SM_CXSMICON);
        let cy = GetSystemMetrics(SM_CYSMICON);
        if let Ok(handle) = LoadImageW(
            Some(instance),
            PCWSTR(APP_ICON_ID as *const u16),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        ) && !handle.is_invalid()
        {
            return Some(HICON(handle.0));
        }
    }
    extract_first_icon()
}

/// 리소스 ID가 다른 빌드용 폴백: 실행 파일의 첫 번째 아이콘.
fn extract_first_icon() -> Option<HICON> {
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

/// BGRA 픽셀을 회색조로 바꾼다 (알파는 유지). 순수 함수: 단위 테스트 대상.
///
/// 색 채널에서만 휘도를 계산하므로 사전 곱셈 알파(채널 ≤ 알파)도 깨지지 않는다.
pub(super) fn desaturate_bgra(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        let (b, g, r) = (px[0] as u32, px[1] as u32, px[2] as u32);
        // ITU-R BT.601 휘도 (정수 근사, 합 1000).
        let lum = ((r * 299 + g * 587 + b * 114) / 1000) as u8;
        px[0] = lum;
        px[1] = lum;
        px[2] = lum;
    }
}

/// `icon`의 회색 사본. 실패하면 `None` (호출자는 원본을 쓴다).
pub(super) fn grayscale_icon(icon: HICON) -> Option<HICON> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let result = build_gray(&info);
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
        result
    }
}

unsafe fn build_gray(info: &ICONINFO) -> Option<HICON> {
    if info.hbmColor.is_invalid() {
        return None; // 흑백 아이콘: 바꿀 색이 없다.
    }
    unsafe {
        let mut bitmap = BITMAP::default();
        let read = GetObjectW(
            info.hbmColor.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bitmap as *mut BITMAP as *mut core::ffi::c_void),
        );
        let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
        if read == 0 || width <= 0 || height <= 0 || width > 512 || height > 512 {
            return None;
        }
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            info.hbmColor,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut core::ffi::c_void),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        if lines <= 0 {
            return None;
        }
        desaturate_bgra(&mut pixels);
        let color = CreateBitmap(
            width,
            height,
            1,
            32,
            Some(pixels.as_ptr() as *const core::ffi::c_void),
        );
        if color.is_invalid() {
            return None;
        }
        let gray = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: info.hbmMask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&gray).ok();
        let _ = DeleteObject(color.into());
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desaturate_keeps_alpha_and_equalizes_channels() {
        // 노란색(R=255,G=200,B=0) 반투명 픽셀 + 완전 투명 픽셀.
        let mut px = vec![0, 200, 255, 128, 10, 20, 30, 0];
        desaturate_bgra(&mut px);
        assert_eq!(px[3], 128, "알파 유지");
        assert_eq!(px[7], 0);
        assert!(px[0] == px[1] && px[1] == px[2]);
        assert_eq!(px[0], ((255 * 299 + 200 * 587) / 1000) as u8);
    }

    #[test]
    fn grayscale_variant_is_created_from_the_shipped_icon() {
        // 실제 GDI 경로: 배포 아이콘(16px)에서 회색 사본을 만들 수 있어야 한다.
        use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, LR_LOADFROMFILE};
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packaging/app_icon.ico")
            .canonicalize()
            .expect("packaging icon exists");
        let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
        unsafe {
            let handle = LoadImageW(
                None,
                PCWSTR(wide.as_ptr()),
                IMAGE_ICON,
                16,
                16,
                LR_LOADFROMFILE,
            )
            .expect("load icon");
            let icon = HICON(handle.0);
            let gray = grayscale_icon(icon).expect("gray icon");
            let mut info = ICONINFO::default();
            GetIconInfo(gray, &mut info).expect("gray icon info");
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
            let _ = DestroyIcon(gray);
            let _ = DestroyIcon(icon);
        }
    }

    #[test]
    fn desaturate_ignores_trailing_partial_pixel() {
        let mut px = vec![1, 2, 3];
        desaturate_bgra(&mut px);
        assert_eq!(px, vec![1, 2, 3]);
    }
}
